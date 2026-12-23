/* Generate f32 bit-pattern layers using darktable's unmodified CPU DWT. */
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "dwt.h"

static void write_floats(const float *values, size_t n)
{
  for(size_t i = 0; i < n; i++)
  {
    uint32_t bits;
    memcpy(&bits, &values[i], sizeof(bits));
    printf("%08" PRIx32 "\n", bits);
  }
}

static void layer(float *values, dwt_params_t *const p, int scale)
{
  if(p->user_data && scale == 2)
    for(size_t i = 0; i < (size_t)p->width * p->height * p->ch; i++) values[i] *= 0.5f;
  if(scale >= 1 && scale <= p->scales + 1)
    write_floats(values, (size_t)p->width * p->height * p->ch);
}

int main(int argc, char **argv)
{
  if(argc != 6) return 1;
  const int width = atoi(argv[1]), height = atoi(argv[2]), scales = atoi(argv[3]);
  const int pattern = atoi(argv[4]);
  const int modify = atoi(argv[5]);
  if(width <= 0 || height <= 0 || scales <= 0) return 1;
  const size_t count = (size_t)width * height * 4;
  float *data = malloc(count * sizeof(float));
  if(!data) return 1;
  for(int y = 0; y < height; y++)
    for(int x = 0; x < width; x++)
      for(int c = 0; c < 4; c++)
      {
        int value;
        switch(pattern)
        {
          case 1: value = (x == width / 2 && y == height / 2) ? 8 + c : 0; break;
          case 2: value = x - y + c; break;
          case 3: value = (y < height / 2) ? -8 : 8; break;
          case 4: value = (x < width / 2) ? -8 : 8; break;
          case 5: value = (x < y) ? -8 : 8; break;
          case 6: value = ((x + y) % 2) ? -8 : 8; break;
          case 7: value = -12 + c; break;
          default: value = (x * 7 + y * 13 + c * 11) % 23 - 8; break;
        }
        data[((size_t)y * width + x) * 4 + c] = value / (pattern == 8 ? 7.0f : 8.0f);
      }
  dwt_params_t *p = dt_dwt_init(data, width, height, 4, scales, 0, 0,
                                modify ? data : NULL, 1.0f);
  if(!p || dwt_get_max_scale(p) < scales) return 1;
  dwt_decompose(p, layer);
  write_floats(data, count);
  dt_dwt_free(p);
  free(data);
  return ferror(stdout) ? 1 : 0;
}
