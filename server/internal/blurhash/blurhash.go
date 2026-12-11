// Package blurhash encodes and validates BlurHash placeholders
// (https://blurha.sh), the short strings clients decode into a blurred
// preview while the real image loads.
package blurhash

import (
	"math"
	"strings"
)

const alphabet = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~"

const (
	minLength = 6
	maxLength = 166
)

var digitOf = func() [256]int8 {
	var table [256]int8
	for i := range table {
		table[i] = -1
	}
	for i := 0; i < len(alphabet); i++ {
		table[alphabet[i]] = int8(i)
	}
	return table
}()

// IsValid reports whether s is a well-formed BlurHash: the right alphabet and
// exactly the length its component header announces.
func IsValid(s string) bool {
	if len(s) < minLength || len(s) > maxLength {
		return false
	}
	for i := 0; i < len(s); i++ {
		if digitOf[s[i]] < 0 {
			return false
		}
	}
	sizeFlag := int(digitOf[s[0]])
	componentsX := sizeFlag%9 + 1
	componentsY := sizeFlag/9 + 1
	return len(s) == 4+2*componentsX*componentsY
}

// Normalize returns s when it is a valid BlurHash and nil otherwise, so a
// corrupt stored value never reaches a client's decoder.
func Normalize(s *string) *string {
	if s == nil || !IsValid(*s) {
		return nil
	}
	return s
}

// Components picks the number of horizontal and vertical components for an
// image so detail follows its aspect ratio.
func Components(width, height int) (x, y int) {
	if width <= 0 || height <= 0 {
		return 1, 1
	}
	xf := math.Sqrt(16 * float64(width) / float64(height))
	yf := xf * float64(height) / float64(width)
	clamp := func(v int) int { return max(1, min(9, v)) }
	return clamp(int(math.Floor(xf)) + 1), clamp(int(math.Floor(yf)) + 1)
}

// Encode computes the BlurHash of an image given as tightly packed RGBA
// bytes (4 per pixel, row-major). Alpha is ignored.
func Encode(rgba []byte, width, height, componentsX, componentsY int) string {
	if width <= 0 || height <= 0 || len(rgba) < width*height*4 {
		return ""
	}
	linear := make([]float64, width*height*3)
	for i := 0; i < width*height; i++ {
		linear[i*3] = srgbToLinear[rgba[i*4]]
		linear[i*3+1] = srgbToLinear[rgba[i*4+1]]
		linear[i*3+2] = srgbToLinear[rgba[i*4+2]]
	}

	cosX := make([]float64, width)
	cosY := make([]float64, height)
	factors := make([][3]float64, 0, componentsX*componentsY)
	scale := 1 / float64(width*height)
	for cy := 0; cy < componentsY; cy++ {
		for j := range cosY {
			cosY[j] = math.Cos(math.Pi * float64(cy) * float64(j) / float64(height))
		}
		for cx := 0; cx < componentsX; cx++ {
			for i := range cosX {
				cosX[i] = math.Cos(math.Pi * float64(cx) * float64(i) / float64(width))
			}
			normalisation := 2.0
			if cx == 0 && cy == 0 {
				normalisation = 1
			}
			var r, g, b float64
			for j := 0; j < height; j++ {
				row := linear[j*width*3 : (j+1)*width*3]
				rowBasis := normalisation * cosY[j]
				for i := 0; i < width; i++ {
					basis := rowBasis * cosX[i]
					r += basis * row[i*3]
					g += basis * row[i*3+1]
					b += basis * row[i*3+2]
				}
			}
			factors = append(factors, [3]float64{r * scale, g * scale, b * scale})
		}
	}

	var out strings.Builder
	out.Grow(4 + 2*len(factors))
	encode83(&out, (componentsX-1)+(componentsY-1)*9, 1)

	dc, ac := factors[0], factors[1:]
	maximum := 1.0
	if len(ac) > 0 {
		// The reference encoder takes the largest signed component here, not
		// the largest magnitude. Matching it keeps hashes identical to the
		// ones already stored.
		actualMax := math.Inf(-1)
		for _, factor := range ac {
			for _, channel := range factor {
				actualMax = math.Max(actualMax, channel)
			}
		}
		quantisedMax := int(math.Max(0, math.Min(82, math.Floor(actualMax*166-0.5))))
		maximum = float64(quantisedMax+1) / 166
		encode83(&out, quantisedMax, 1)
	} else {
		encode83(&out, 0, 1)
	}

	encode83(&out, linearToSRGB(dc[0])<<16+linearToSRGB(dc[1])<<8+linearToSRGB(dc[2]), 4)
	for _, factor := range ac {
		encode83(&out, quantiseAC(factor[0], maximum)*19*19+
			quantiseAC(factor[1], maximum)*19+
			quantiseAC(factor[2], maximum), 2)
	}
	return out.String()
}

var srgbToLinear = func() [256]float64 {
	var table [256]float64
	for i := range table {
		v := float64(i) / 255
		if v <= 0.04045 {
			table[i] = v / 12.92
		} else {
			table[i] = math.Pow((v+0.055)/1.055, 2.4)
		}
	}
	return table
}()

func linearToSRGB(value float64) int {
	v := math.Max(0, math.Min(1, value))
	if v <= 0.0031308 {
		return int(v*12.92*255 + 0.5)
	}
	return int((1.055*math.Pow(v, 1/2.4)-0.055)*255 + 0.5)
}

func quantiseAC(value, maximum float64) int {
	v := value / maximum
	signPow := math.Copysign(math.Sqrt(math.Abs(v)), v)
	return int(math.Max(0, math.Min(18, math.Floor(signPow*9+9.5))))
}

func encode83(out *strings.Builder, value, length int) {
	var digits [4]byte
	for i := length - 1; i >= 0; i-- {
		digits[i] = alphabet[value%83]
		value /= 83
	}
	out.Write(digits[:length])
}
