use crate::Sample;
use std::f64::consts::TAU;

pub(crate) fn multiply([ar, ai]: Sample, [br, bi]: Sample) -> Sample {
    [ar * br - ai * bi, ar * bi + ai * br]
}

/// Radix-2 complex FFT. The inverse transform is unnormalized.
pub(crate) struct Fft {
    reversed: Vec<usize>,
    roots: Vec<Sample>,
}

impl Fft {
    pub(crate) fn new(size: usize) -> Self {
        assert!(size.is_power_of_two() && size >= 2);
        let shift = usize::BITS - size.trailing_zeros();
        let reversed = (0..size)
            .map(|index| index.reverse_bits() >> shift)
            .collect();
        let roots = (0..size / 2)
            .map(|index| {
                let (sin, cos) = (-TAU * index as f64 / size as f64).sin_cos();
                [cos as f32, sin as f32]
            })
            .collect();
        Self { reversed, roots }
    }

    pub(crate) fn transform(&self, values: &mut [Sample], inverse: bool) {
        let size = self.reversed.len();
        assert_eq!(values.len(), size);
        for (index, &reverse) in self.reversed.iter().enumerate() {
            if index < reverse {
                values.swap(index, reverse);
            }
        }

        let sign = if inverse { -1.0 } else { 1.0 };
        let mut width = 2;
        while width <= size {
            let half = width / 2;
            let root_stride = size / width;
            for chunk in values.chunks_exact_mut(width) {
                let (left, right) = chunk.split_at_mut(half);
                for (index, (a, b)) in left.iter_mut().zip(right).enumerate() {
                    let [twiddle_real, twiddle_imag] = self.roots[index * root_stride];
                    let [real, imag] = multiply(*b, [twiddle_real, sign * twiddle_imag]);
                    *b = [a[0] - real, a[1] - imag];
                    *a = [a[0] + real, a[1] + imag];
                }
            }
            width *= 2;
        }
    }
}
