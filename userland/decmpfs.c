// Descomprime arquivos APFS/HFS+ "decmpfs" guardados na resource fork (tipos 8=LZVN, 12=LZFSE).
// Uso: decmpfs <xattr com.apple.decmpfs> <resource fork> <saida>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include "lzfse.h"
#include "lzfse_internal.h"
#include "lzvn_decode_base.h"
#include "libzbitmap.h"

static size_t lzvn_chunk(uint8_t *dst, size_t want, const uint8_t *src, size_t len) {
  lzvn_decoder_state st; memset(&st, 0, sizeof st);
  st.src = src; st.src_end = src + len; st.dst = dst; st.dst_begin = dst; st.dst_end = dst + want;
  lzvn_decode(&st);
  return (size_t)(st.dst - st.dst_begin);
}

static uint8_t *slurp(const char *p, size_t *n) {
  FILE *f = fopen(p, "rb"); if (!f) { perror(p); exit(1); }
  fseek(f, 0, SEEK_END); *n = ftell(f); fseek(f, 0, SEEK_SET);
  uint8_t *b = malloc(*n + 1); if (fread(b, 1, *n, f) != *n) { perror("read"); exit(1); }
  fclose(f); return b;
}

int main(int argc, char **argv) {
  if (argc != 4) { fprintf(stderr, "uso: decmpfs attr rsrc out\n"); return 1; }
  size_t an, rn; uint8_t *a = slurp(argv[1], &an), *r = slurp(argv[2], &rn);
  if (an < 16) { fprintf(stderr, "attr curto (%zu)\n", an); return 2; }
  uint32_t type; uint64_t size; memcpy(&type, a + 4, 4); memcpy(&size, a + 8, 8);
  fprintf(stderr, "decmpfs tipo=%u tamanho=%llu rsrc=%zu\n", type, (unsigned long long)size, rn);
  if (type != 8 && type != 12 && type != 14) { fprintf(stderr, "tipo %u nao suportado\n", type); return 3; }
  size_t nch = (size + 65535) / 65536;
  uint32_t *off = (uint32_t *)r;
  uint8_t *out = malloc(size ? size : 1);
  for (size_t i = 0; i < nch; i++) {
    size_t s = off[i], e = off[i + 1];
    if (e > rn || s >= e) { fprintf(stderr, "chunk %zu invalido (%zu..%zu)\n", i, s, e); return 4; }
    size_t want = size - i * 65536; if (want > 65536) want = 65536;
    uint8_t *src = r + s; size_t len = e - s, got;
    if (type == 8) {
      if (src[0] == 0x06) { memcpy(out + i * 65536, src + 1, want); got = want; }
      else got = lzvn_chunk(out + i * 65536, want, src, len);
    } else if (type == 14) {
      if (src[0] == 0xff) { memcpy(out + i * 65536, src + 1, want); got = want; }
      else { size_t ol = 0; int rc = zbm_decompress(out + i * 65536, want, src, len, &ol);
             if (rc) { fprintf(stderr, "zbm chunk %zu rc=%d len=%zu b0=%02x\n", i, rc, len, src[0]); return 6; }
             got = ol; }
    } else {
      if (src[0] == 0xff) { memcpy(out + i * 65536, src + 1, want); got = want; }
      else got = lzfse_decode_buffer(out + i * 65536, want, src, len, NULL);
    }
    if (got != want) { fprintf(stderr, "chunk %zu: obteve %zu esperava %zu\n", i, got, want); return 5; }
  }
  FILE *o = fopen(argv[3], "wb"); fwrite(out, 1, size, o); fclose(o);
  return 0;
}
