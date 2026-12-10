/**
 * BlurHash (https://blurha.sh): validation, the average colour, and the
 * decoder and encoder. A hash is base83: one size flag (component counts),
 * one quantised maximum AC value, the DC term (average colour, 4 digits),
 * then 2 digits per AC term.
 */

const ALPHABET =
  "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~"
const ALPHABET_SET = new Set(ALPHABET)

const MIN_LENGTH = 6
const MAX_LENGTH = 166

export function isBlurHash(value: unknown): value is string {
  if (typeof value !== "string") return false
  if (value.length < MIN_LENGTH || value.length > MAX_LENGTH) return false
  for (const char of value) {
    if (!ALPHABET_SET.has(char)) return false
  }
  return value.length === expectedLength(value)
}

export function normalizeBlurHash(value: string | null): string | null {
  return isBlurHash(value) ? value : null
}

/** The hash's DC term as an `rgb()` colour, or null for an invalid hash. */
export function blurHashAverageColor(hash: string): string | null {
  if (!isBlurHash(hash)) return null
  const value = decode83(hash.slice(2, 6))
  return `rgb(${value >> 16} ${(value >> 8) & 0xff} ${value & 0xff})`
}

/** Component counts for an image of this shape: more along the long side. */
export function blurHashComponents(width: number, height: number) {
  if (width <= 0 || height <= 0) return { x: 1, y: 1 }
  const xCompF = Math.sqrt((16 * width) / height)
  const yCompF = (xCompF * height) / width
  return {
    x: clampComponent(Math.floor(xCompF) + 1),
    y: clampComponent(Math.floor(yCompF) + 1),
  }
}

/**
 * RGBA pixels (`width * height * 4` bytes) for a valid hash. `punch` scales
 * the AC terms, as in the reference decoder.
 */
export function decodeBlurHash(
  hash: string,
  width: number,
  height: number,
  punch = 1,
): Uint8ClampedArray {
  const sizeFlag = decode83(hash.charAt(0))
  const componentsX = (sizeFlag % 9) + 1
  const componentsY = Math.floor(sizeFlag / 9) + 1
  const maximumValue = ((decode83(hash.charAt(1)) + 1) / 166) * punch

  const colors: [number, number, number][] = []
  for (let index = 0; index < componentsX * componentsY; index += 1) {
    if (index === 0) {
      const value = decode83(hash.slice(2, 6))
      colors.push([
        srgbToLinear(value >> 16),
        srgbToLinear((value >> 8) & 255),
        srgbToLinear(value & 255),
      ])
    } else {
      const value = decode83(hash.slice(4 + index * 2, 6 + index * 2))
      colors.push([
        signPow((Math.floor(value / (19 * 19)) - 9) / 9, 2) * maximumValue,
        signPow(((Math.floor(value / 19) % 19) - 9) / 9, 2) * maximumValue,
        signPow(((value % 19) - 9) / 9, 2) * maximumValue,
      ])
    }
  }

  const pixels = new Uint8ClampedArray(width * height * 4)
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      let r = 0
      let g = 0
      let b = 0
      for (let j = 0; j < componentsY; j += 1) {
        const basisY = Math.cos((Math.PI * y * j) / height)
        for (let i = 0; i < componentsX; i += 1) {
          const basis = Math.cos((Math.PI * x * i) / width) * basisY
          const color = colors[i + j * componentsX]
          if (!color) continue
          r += color[0] * basis
          g += color[1] * basis
          b += color[2] * basis
        }
      }
      const offset = 4 * (x + y * width)
      pixels[offset] = linearToSrgb(r)
      pixels[offset + 1] = linearToSrgb(g)
      pixels[offset + 2] = linearToSrgb(b)
      pixels[offset + 3] = 255
    }
  }
  return pixels
}

/** Encodes RGBA pixels with the given component counts (1-9 each). */
export function encodeBlurHash(
  pixels: Uint8ClampedArray,
  width: number,
  height: number,
  componentsX: number,
  componentsY: number,
): string {
  const factors: [number, number, number][] = []
  for (let j = 0; j < componentsY; j += 1) {
    for (let i = 0; i < componentsX; i += 1) {
      const normalisation = i === 0 && j === 0 ? 1 : 2
      let r = 0
      let g = 0
      let b = 0
      for (let y = 0; y < height; y += 1) {
        const basisY = Math.cos((Math.PI * j * y) / height)
        for (let x = 0; x < width; x += 1) {
          const basis =
            normalisation * Math.cos((Math.PI * i * x) / width) * basisY
          const offset = 4 * (x + y * width)
          r += basis * srgbToLinear(pixels[offset] ?? 0)
          g += basis * srgbToLinear(pixels[offset + 1] ?? 0)
          b += basis * srgbToLinear(pixels[offset + 2] ?? 0)
        }
      }
      const scale = 1 / (width * height)
      factors.push([r * scale, g * scale, b * scale])
    }
  }

  const [dc = [0, 0, 0], ...ac] = factors
  let hash = encode83(componentsX - 1 + (componentsY - 1) * 9, 1)

  let maximumValue = 1
  if (ac.length > 0) {
    const actualMaximum = Math.max(
      ...ac.flatMap((factor) => factor.map(Math.abs)),
    )
    const quantised = Math.floor(
      Math.max(0, Math.min(82, Math.floor(actualMaximum * 166 - 0.5))),
    )
    maximumValue = (quantised + 1) / 166
    hash += encode83(quantised, 1)
  } else {
    hash += encode83(0, 1)
  }

  hash += encode83(
    (linearToSrgb(dc[0]) << 16) +
      (linearToSrgb(dc[1]) << 8) +
      linearToSrgb(dc[2]),
    4,
  )
  for (const factor of ac) {
    const quantise = (value: number) =>
      Math.floor(
        Math.max(
          0,
          Math.min(
            18,
            Math.floor(signPow(value / maximumValue, 0.5) * 9 + 9.5),
          ),
        ),
      )
    hash += encode83(
      quantise(factor[0]) * 19 * 19 +
        quantise(factor[1]) * 19 +
        quantise(factor[2]),
      2,
    )
  }
  return hash
}

function expectedLength(hash: string): number {
  const sizeFlag = decode83(hash.charAt(0))
  if (sizeFlag < 0) return -1
  const componentsX = (sizeFlag % 9) + 1
  const componentsY = Math.floor(sizeFlag / 9) + 1
  return 4 + 2 * componentsX * componentsY
}

function decode83(value: string): number {
  let result = 0
  for (const char of value) {
    const digit = ALPHABET.indexOf(char)
    if (digit < 0) return -1
    result = result * 83 + digit
  }
  return result
}

function encode83(value: number, length: number): string {
  let result = ""
  for (let index = 1; index <= length; index += 1) {
    const digit = Math.floor(value / 83 ** (length - index)) % 83
    result += ALPHABET.charAt(digit)
  }
  return result
}

function srgbToLinear(value: number): number {
  const channel = value / 255
  return channel <= 0.04045
    ? channel / 12.92
    : ((channel + 0.055) / 1.055) ** 2.4
}

function linearToSrgb(value: number): number {
  const channel = Math.max(0, Math.min(1, value))
  return channel <= 0.0031308
    ? Math.trunc(channel * 12.92 * 255 + 0.5)
    : Math.trunc((1.055 * channel ** (1 / 2.4) - 0.055) * 255 + 0.5)
}

function signPow(value: number, exponent: number): number {
  return Math.sign(value) * Math.abs(value) ** exponent
}

function clampComponent(value: number): number {
  return Math.max(1, Math.min(9, value))
}
