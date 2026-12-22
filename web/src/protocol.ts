export interface Setup {
  file: File;
  startTow?: number;
  nav: File | null;
  format: string;
  rate: number;
  ifHz: number;
  week: number;
  surfacePrn: number;
  backend: 'cpu' | 'gpu';
}

export interface Fix {
  week: number;
  tow: number;
  lat: number;
  lon: number;
  alt: number;
  ecef: number[];
  iterations: number[];
  sky: number[];
}

export interface BurstPoint {
  second: number;
  fix: Fix | null;
  before: number[];
}

export type ReceiverMessage =
  | { type: 'burst'; point: BurstPoint; bytes: number; total: number; windows: number; calibration: number[] }
  | { type: 'status'; message: string }
  | { type: 'acquired'; backend: string; elapsedMs: number; peaks: Float64Array; powers: Float32Array; frequencies: Int32Array }
  | { type: 'progress'; bytes: number; total: number; epochs: Float64Array; frames: Float64Array; fix: Fix | null }
  | { type: 'done'; fix: Fix | null }
  | { type: 'error'; message: string };
