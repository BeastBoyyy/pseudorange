//! Native WebGPU acquisition using the same WGSL kernels as the dashboard.

use pseudorange_core::{
    AcquisitionConfig, AcquisitionResult, Sample, ca_code, prepare_acquisition_grid,
    reduce_acquisition_grid,
};
use std::borrow::Cow;
use std::error::Error;
use std::f64::consts::TAU;
use std::sync::mpsc;
use std::time::Instant;
use wgpu::util::DeviceExt;

const BINS: u64 = 4096;
const PRNS: u32 = 32;
const SHADER: &str = include_str!("../../web/src/acquisition.wgsl");

pub fn acquire(
    samples: &[Sample],
    rate: f64,
    search: AcquisitionConfig,
) -> Result<AcquisitionResult, Box<dyn Error>> {
    let task = Instant::now();
    let grid = prepare_acquisition_grid(samples, rate, search)?;
    let output = pollster::block_on(run(&grid, search))?;
    eprintln!(
        "Native GPU total: {:.3} ms",
        task.elapsed().as_secs_f64() * 1000.0
    );
    Ok(output)
}

async fn run(
    grid: &[Sample],
    search: AcquisitionConfig,
) -> Result<AcquisitionResult, Box<dyn Error>> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::METAL,
        ..Default::default()
    });
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await?;
    if adapter.limits().max_compute_workgroup_storage_size < (BINS * 8) as u32 {
        return Err(
            "the GPU cannot provide 32 KiB of workgroup memory for the acquisition FFT".into(),
        );
    }
    let descriptor = wgpu::DeviceDescriptor {
        label: Some("Pseudorange native GPU"),
        required_limits: wgpu::Limits {
            max_compute_workgroup_storage_size: (BINS * 8) as u32,
            ..wgpu::Limits::default()
        },
        ..Default::default()
    };
    let (device, queue) = adapter.request_device(&descriptor).await?;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("GPS C/A correlation kernels"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
    });

    let side = search.max_doppler_hz / search.doppler_step_hz;
    let rows = side * 2 + 1;
    let periods = search.periods as u32;
    let power_size = u64::from(PRNS) * u64::from(rows) * BINS * 4;
    let spectrum_size = u64::from(rows) * u64::from(periods) * BINS * 8;
    let max_binding = u64::from(device.limits().max_storage_buffer_binding_size);
    if power_size > max_binding || spectrum_size > max_binding {
        return Err("the acquisition search exceeds this GPU's storage binding size".into());
    }

    let mut settings = Vec::new();
    settings.extend(periods.to_le_bytes());
    settings.extend(rows.to_le_bytes());
    settings.extend((-(side as i32) * search.doppler_step_hz as i32).to_le_bytes());
    settings.extend(search.doppler_step_hz.to_le_bytes());
    let samples: Vec<u8> = grid
        .iter()
        .flatten()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let chips: Vec<u8> = (1..=PRNS as u8)
        .flat_map(|prn| ca_code(prn).unwrap())
        .flat_map(|chip| i32::from(chip).to_le_bytes())
        .collect();
    let roots: Vec<u8> = (0..BINS / 2)
        .flat_map(|index| {
            let (sin, cos) = (-TAU * index as f64 / BINS as f64).sin_cos();
            [cos as f32, sin as f32]
        })
        .flat_map(f32::to_le_bytes)
        .collect();

    let init = |label, bytes, usage| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytes,
            usage,
        })
    };
    let empty = |label, size, usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let storage = wgpu::BufferUsages::STORAGE;
    let buffers = [
        init("Search parameters", &settings, wgpu::BufferUsages::UNIFORM),
        init("Acquisition grid", &samples, storage),
        init("C/A chips", &chips, storage),
        empty("Wiped spectra", spectrum_size, storage),
        empty("Code spectra", u64::from(PRNS) * BINS * 8, storage),
        empty(
            "Correlation powers",
            power_size,
            storage | wgpu::BufferUsages::COPY_SRC,
        ),
        init("FFT roots", &roots, storage),
    ];
    let layout_entries: Vec<_> = (0..buffers.len())
        .map(|binding| {
            let ty = match binding {
                0 => wgpu::BufferBindingType::Uniform,
                1 | 2 | 6 => wgpu::BufferBindingType::Storage { read_only: true },
                _ => wgpu::BufferBindingType::Storage { read_only: false },
            };
            wgpu::BindGroupLayoutEntry {
                binding: binding as u32,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }
        })
        .collect();
    let binding_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Acquisition bindings"),
        entries: &layout_entries,
    });
    let bindings: Vec<_> = buffers
        .iter()
        .enumerate()
        .map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding: binding as u32,
            resource: buffer.as_entire_binding(),
        })
        .collect();
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Acquisition buffers"),
        layout: &binding_layout,
        entries: &bindings,
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Acquisition pipeline layout"),
        bind_group_layouts: &[&binding_layout],
        push_constant_ranges: &[],
    });
    let stages = [
        ("transform_code", PRNS, 1),
        ("wipe_and_transform", rows, periods),
        ("correlate", PRNS, rows),
    ];
    let pipelines = stages.map(|(entry, _, _)| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&layout),
            module: &module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        })
    });
    let staging = empty(
        "Power readback",
        power_size,
        wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    );
    let start = Instant::now();
    let mut commands = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Batched acquisition"),
    });
    for ((entry, x, y), pipeline) in stages.into_iter().zip(&pipelines) {
        let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(entry),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(x, y, 1);
    }
    commands.copy_buffer_to_buffer(&buffers[5], 0, &staging, 0, power_size);
    queue.submit([commands.finish()]);
    let (sender, receiver) = mpsc::sync_channel(1);
    let slice = staging.slice(..);
    slice.map_async(wgpu::MapMode::Read, move |status| {
        let _ = sender.send(status);
    });
    device.poll(wgpu::PollType::wait_indefinitely())?;
    receiver.recv()??;
    let data = slice.get_mapped_range();
    let powers: Vec<_> = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect();
    drop(data);
    staging.unmap();
    let info = adapter.get_info();
    eprintln!("Native GPU adapter: {} ({:?})", info.name, info.backend);
    eprintln!(
        "Native GPU dispatch and power readback: {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    Ok(reduce_acquisition_grid(&powers, search)?)
}
