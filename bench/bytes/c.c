/* FNV-1a over a million bytes, fifty times over, written in C by hand. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int main(void) {
  uint32_t n = 1000000, h = 2166136261u;
  uint8_t *b = malloc(n);
  for (uint32_t i = 0; i < n; i++) b[i] = (uint8_t)(i * 7 + 3);
  for (int r = 0; r < 50; r++)
    for (uint32_t i = 0; i < n; i++) h = (h ^ b[i]) * 16777619u;
  free(b);
  printf("%u\n", h);
  return 0;
}
