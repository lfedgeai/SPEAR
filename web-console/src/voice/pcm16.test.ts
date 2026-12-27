// Known sample vectors verify the wire format independently of the encoder.
// 用已知采样向量独立验证编码器的字节格式。
import { expect, it } from 'vitest'
import { encodePcm16le, mixToMono, resampleLinear } from './pcm16'

it('saturates both extremes and encodes signed samples little-endian', () => {
  expect([...encodePcm16le(Float32Array.of(-2, -1, -0.5, 0, 0.5, 1, 2))]).toEqual([
    0, 128, 0, 128, 0, 192, 0, 0, 0, 64, 255, 127, 255, 127,
  ])
})

it('mixes channels by averaging simultaneous samples', () => {
  const left = Float32Array.of(1, -1)
  expect([...mixToMono([])]).toEqual([])
  expect([...mixToMono([left])]).toEqual([1, -1])
  expect([...mixToMono([left, Float32Array.of(-1, 0)])]).toEqual([0, -0.5])
})

it.each([
  [2, 4, [0, 0.5, 1, 0, -1, -1]],
  [3, 2, [0, 0]],
  [3, 3, [0, 1, -1]],
  [0, 3, []],
  [3, 0, []],
  [8, 1, []],
] as const)('resamples a ramp from %i to %i', (inputRate, outputRate, expected) => {
  expect([...resampleLinear({ input: Float32Array.of(0, 1, -1), inputRate, outputRate })]).toEqual(expected)
})
