/* SPOILER: source of C21, Tell me your constants. Box 4 is the altered one. */
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define OWN_FUNCTION __attribute__((noinline)) static
#define MAX 192

typedef uint8_t u8;
typedef uint32_t u32;

static const u8 key[32] = { @KEY@ };

static u32 rol(u32 x, int n) { return x << n | x >> (32 - n); }
static u32 ror(u32 x, int n) { return x >> n | x << (32 - n); }

static u32 little(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }
static u32 big(const u8 *p) { return (u32)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }

static void put_little(u8 *p, u32 x)
{
    for (int i = 0; i < 4; i++)
        p[i] = x >> 8 * i;
}

static void put_big(u8 *p, u32 x)
{
    for (int i = 0; i < 4; i++)
        p[i] = x >> (24 - 8 * i);
}

/* Each box reads n bytes at data, which has room for padding, and returns the length of out. */

static void quarter(u32 *s, int a, int b, int c, int d)
{
    s[a] += s[b]; s[d] = rol(s[d] ^ s[a], 16);
    s[c] += s[d]; s[b] = rol(s[b] ^ s[c], 12);
    s[a] += s[b]; s[d] = rol(s[d] ^ s[a], 8);
    s[c] += s[d]; s[b] = rol(s[b] ^ s[c], 7);
}

OWN_FUNCTION int chacha20(u8 *data, int n, u8 *out)
{
    for (int at = 0; at < n; at += 64) {
        u32 s[16] = { 0x61707865, 0x3320646e, 0x79622d32, 0x6b206574 }, w[16];
        for (int i = 0; i < 8; i++)
            s[4 + i] = little(key + 4 * i);
        s[12] = at / 64;
        memcpy(w, s, sizeof s);
        for (int i = 0; i < 10; i++) {
            quarter(w, 0, 4, 8, 12);
            quarter(w, 1, 5, 9, 13);
            quarter(w, 2, 6, 10, 14);
            quarter(w, 3, 7, 11, 15);
            quarter(w, 0, 5, 10, 15);
            quarter(w, 1, 6, 11, 12);
            quarter(w, 2, 7, 8, 13);
            quarter(w, 3, 4, 9, 14);
        }
        for (int i = 0; i < 16; i++) {
            u8 stream[4];
            put_little(stream, w[i] + s[i]);
            for (int j = 0; j < 4 && at + 4 * i + j < n; j++)
                out[at + 4 * i + j] = data[at + 4 * i + j] ^ stream[j];
        }
    }
    return n;
}

/* The padding that MD5, SHA-1 and SHA-256 share, except for the order of the length's bytes. */
static int pad(u8 *data, int n, int big_end)
{
    int end = (n + 8) / 64 * 64 + 64;
    data[n] = 0x80;
    memset(data + n + 1, 0, end - n - 1);
    if (big_end)
        put_big(data + end - 4, 8 * n);
    else
        put_little(data + end - 8, 8 * n);
    return end;
}

static const u32 md5_k[64] = { @MD5_K@ };
static const u8 md5_shift[16] = { 7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21 };

OWN_FUNCTION int md5(u8 *data, int n, u8 *out)
{
    u32 h[4] = { 0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476 };
    int end = pad(data, n, 0);
    for (u8 *block = data; block < data + end; block += 64) {
        u32 a = h[0], b = h[1], c = h[2], d = h[3];
        for (int i = 0; i < 64; i++) {
            u32 f;
            int g;
            if (i < 16)
                f = (b & c) | (~b & d), g = i;
            else if (i < 32)
                f = (d & b) | (~d & c), g = (5 * i + 1) % 16;
            else if (i < 48)
                f = b ^ c ^ d, g = (3 * i + 5) % 16;
            else
                f = c ^ (b | ~d), g = 7 * i % 16;
            u32 next = b + rol(a + f + md5_k[i] + little(block + 4 * g), md5_shift[i / 16 * 4 + i % 4]);
            a = d, d = c, c = b, b = next;
        }
        h[0] += a, h[1] += b, h[2] += c, h[3] += d;
    }
    for (int i = 0; i < 4; i++)
        put_little(out + 4 * i, h[i]);
    return 16;
}

OWN_FUNCTION int rc4(u8 *data, int n, u8 *out)
{
    u8 s[256], t, j = 0;
    for (int i = 0; i < 256; i++)
        s[i] = i;
    for (int i = 0; i < 256; i++) {
        j += s[i] + key[i % 16];
        t = s[i], s[i] = s[j], s[j] = t;
    }
    j = 0;
    for (int k = 0; k < n; k++) {
        u8 i = k + 1;
        j += s[i];
        t = s[i], s[i] = s[j], s[j] = t;
        out[k] = data[k] ^ s[(u8)(s[i] + s[j])];
    }
    return n;
}

static const u8 sbox[256] = { @SBOX@ };

static u8 twice(u8 x) { return x << 1 ^ (x >> 7) * 0x1b; }

OWN_FUNCTION int aes128(u8 *data, int n, u8 *out)
{
    u8 round_key[176], rcon = 1;
    memcpy(round_key, key + 16, 16);
    for (int i = 16; i < 176; i += 4) {
        u8 t[4];
        memcpy(t, round_key + i - 4, 4);
        if (i % 16 == 0) {
            u8 first = t[0];
            t[0] = sbox[t[1]] ^ rcon, t[1] = sbox[t[2]], t[2] = sbox[t[3]], t[3] = sbox[first];
            rcon = twice(rcon);
        }
        for (int j = 0; j < 4; j++)
            round_key[i + j] = round_key[i + j - 16] ^ t[j];
    }
    int end = (n + 15) / 16 * 16;
    memset(data + n, 0, end - n);
    for (int at = 0; at < end; at += 16) {
        u8 s[16], t[16];
        for (int i = 0; i < 16; i++)
            s[i] = data[at + i] ^ round_key[i];
        for (int round = 1; round <= 10; round++) {
            for (int i = 0; i < 16; i++)
                t[i] = sbox[s[(i + 4 * (i % 4)) % 16]];
            for (int c = 0; c < 16; c += 4) {
                u8 all = t[c] ^ t[c + 1] ^ t[c + 2] ^ t[c + 3];
                for (int i = 0; i < 4; i++)
                    s[c + i] = round == 10 ? t[c + i] : t[c + i] ^ all ^ twice(t[c + i] ^ t[c + (i + 1) % 4]);
            }
            for (int i = 0; i < 16; i++)
                s[i] ^= round_key[16 * round + i];
        }
        memcpy(out + at, s, 16);
    }
    return end;
}

OWN_FUNCTION int crc32(u8 *data, int n, u8 *out)
{
    u32 crc = 0xffffffff;
    for (int i = 0; i < n; i++) {
        crc ^= data[i];
        for (int bit = 0; bit < 8; bit++)
            crc = crc >> 1 ^ (crc & 1 ? 0xedb88320 : 0);
    }
    put_big(out, ~crc);
    return 4;
}

OWN_FUNCTION int xtea(u8 *data, int n, u8 *out)
{
    int end = (n + 7) / 8 * 8;
    memset(data + n, 0, end - n);
    for (int at = 0; at < end; at += 8) {
        u32 a = big(data + at), b = big(data + at + 4), sum = 0;
        for (int i = 0; i < 32; i++) {
            a += ((b << 4 ^ b >> 5) + b) ^ (sum + big(key + 4 * (sum & 3)));
            sum += 0x9e3779b9;
            b += ((a << 4 ^ a >> 5) + a) ^ (sum + big(key + 4 * (sum >> 11 & 3)));
        }
        put_big(out + at, a);
        put_big(out + at + 4, b);
    }
    return end;
}

static const u32 sha256_k[64] = { @SHA256_K@ };

OWN_FUNCTION int sha256(u8 *data, int n, u8 *out)
{
    u32 h[8] = { 0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19 };
    int end = pad(data, n, 1);
    for (u8 *block = data; block < data + end; block += 64) {
        u32 w[64], v[8];
        for (int i = 0; i < 16; i++)
            w[i] = big(block + 4 * i);
        for (int i = 16; i < 64; i++) {
            u32 x = w[i - 15], y = w[i - 2];
            w[i] = w[i - 16] + w[i - 7] + (ror(x, 7) ^ ror(x, 18) ^ x >> 3) + (ror(y, 17) ^ ror(y, 19) ^ y >> 10);
        }
        memcpy(v, h, sizeof h);
        for (int i = 0; i < 64; i++) {
            u32 a = v[0], e = v[4];
            u32 x = v[7] + (ror(e, 6) ^ ror(e, 11) ^ ror(e, 25)) + ((e & v[5]) ^ (~e & v[6])) + sha256_k[i] + w[i];
            u32 y = (ror(a, 2) ^ ror(a, 13) ^ ror(a, 22)) + ((a & v[1]) ^ (a & v[2]) ^ (v[1] & v[2]));
            for (int j = 7; j; j--)
                v[j] = v[j - 1];
            v[4] += x;
            v[0] = x + y;
        }
        for (int i = 0; i < 8; i++)
            h[i] += v[i];
    }
    for (int i = 0; i < 8; i++)
        put_big(out + 4 * i, h[i]);
    return 32;
}

OWN_FUNCTION int sha1(u8 *data, int n, u8 *out)
{
    u32 h[5] = { 0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0 };
    int end = pad(data, n, 1);
    for (u8 *block = data; block < data + end; block += 64) {
        u32 w[80], a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
        for (int i = 0; i < 80; i++)
            w[i] = i < 16 ? big(block + 4 * i) : rol(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
        for (int i = 0; i < 80; i++) {
            u32 f;
            if (i < 20)
                f = ((b & c) | (~b & d)) + 0x5a827999;
            else if (i < 40)
                f = (b ^ c ^ d) + 0x6ed9eba1;
            else if (i < 60)
                f = ((b & c) | (b & d) | (c & d)) + 0x8f1bbcdc;
            else
                f = (b ^ c ^ d) + 0xca62c1d6;
            f += rol(a, 5) + e + w[i];
            e = d, d = c, c = rol(b, 30), b = a, a = f;
        }
        h[0] += a, h[1] += b, h[2] += c, h[3] += d, h[4] += e;
    }
    for (int i = 0; i < 5; i++)
        put_big(out + 4 * i, h[i]);
    return 20;
}

static int (*const boxes[8])(u8 *, int, u8 *) = { chacha20, md5, rc4, aes128, crc32, xtea, sha256, sha1 };

int main(int argc, char **argv)
{
    static u8 data[MAX + 64], out[MAX + 64];
    size_t n = argc == 3 ? strlen(argv[2]) : 0;
    if (!n || n > MAX - 16 || argv[1][0] < '1' || argv[1][0] > '8' || argv[1][1]) {
        puts("usage: constants BOX TEXT\nBOX is a number from 1 to 8.");
        return 2;
    }
    memcpy(data, argv[2], n);
    int length = boxes[argv[1][0] - '1'](data, n, out);
    for (int i = 0; i < length; i++)
        printf("%02x", out[i]);
    puts("");
    return 0;
}
