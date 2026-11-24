/* Ground-truth harness: decode BC7 blocks with bcdec.h itself.
 *
 * Reads hex blocks on stdin, one per line, and prints 64 hex bytes per block.
 * Built purely to settle the alpha-rotation mapping, which two sources disagree
 * on: bcdec's comment says rotation 1 swaps A with R, while its own storage
 * order suggests otherwise.
 */
#define BCDEC_IMPLEMENTATION
#define BCDEC_USE_SSE 0
#include "bcdec.h"

#include <stdio.h>
#include <string.h>
#include <stdlib.h>

int main(void) {
    char line[256];
    while (fgets(line, sizeof(line), stdin)) {
        unsigned char block[16];
        unsigned char out[4 * 4 * 4];
        int n = 0;
        for (const char *p = line; *p && n < 16; ) {
            while (*p == ' ' || *p == ',' || *p == '\n' || *p == '\r') p++;
            if (!*p) break;
            char byte[3] = { p[0], p[1], 0 };
            block[n++] = (unsigned char)strtoul(byte, NULL, 16);
            p += 2;
        }
        if (n != 16) continue;
        memset(out, 0, sizeof(out));
        bcdec_bc7(block, out, 4 * 4);
        for (int i = 0; i < 64; i++) printf("%02X", out[i]);
        printf("\n");
    }
    return 0;
}