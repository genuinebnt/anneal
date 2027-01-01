/* SPOILER: source of the level 1 boss. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static const unsigned char badge_want[8] = { @BADGE@ };
static const unsigned char floor_map[8] = { @MAP@ };
static const unsigned char closing[] = { @CLOSING@ };

static int read_line(const char *prompt, char *out, int size)
{
    printf("%s", prompt);
    fflush(stdout);
    if (!fgets(out, size, stdin))
        return 0;
    out[strcspn(out, "\r\n")] = 0;
    return 1;
}

static int badge(const char *s)
{
    if (strlen(s) != 8)
        return 0;
    for (int i = 0; i < 8; i++) {
        unsigned char c = (unsigned char)s[i];
        switch (i & 3) {
        case 0: c ^= 0x21; break;
        case 1: c += 7; break;
        case 2: c = (unsigned char)~c; break;
        case 3: c -= 5; break;
        }
        if (c != badge_want[i])
            return 0;
    }
    return 1;
}

static int safe(void)
{
    char line[64];
    uint32_t x = (uint32_t)time(NULL) ^ 0x0ddba115;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    uint32_t mask = x * 0x9e3779b1u;
    volatile uint32_t hidden = (x % 10000000) ^ mask;

    if (!read_line("The safe has a new number every night, from 0 to 9999999.\nNumber: ", line, sizeof line))
        return 0;
    return ((uint32_t)strtoul(line, NULL, 10) ^ mask) == hidden;
}

static int walk(const char *s)
{
    int row = 0, col = 0;
    size_t n = strlen(s);
    if (n != @STEPS@)
        return 0;
    for (; *s; s++) {
        switch (*s) {
        case 'u': row--; break;
        case 'd': row++; break;
        case 'l': col--; break;
        case 'r': col++; break;
        default: return 0;
        }
        if (row < 0 || row > 7 || col < 0 || col > 7)
            return 0;
        if (floor_map[row] >> (7 - col) & 1)
            return 0;
    }
    return row == 7 && col == 7;
}

int main(void)
{
    char name[64], path[64];

    puts("NIGHT SHIFT\nGet past the badge reader, the safe and the dark hall.\n");
    if (!read_line("Badge: ", name, sizeof name) || !badge(name)) {
        puts("The reader blinks red.");
        return 1;
    }
    puts("The reader blinks green.\n");
    if (!safe()) {
        puts("The safe stays shut.");
        return 1;
    }
    puts("The safe swings open. Inside is a torch with no batteries.\n");
    if (!read_line("The hall is dark. Which way do you walk? ", path, sizeof path) || !walk(path)) {
        puts("You walk into something. The alarm rings.");
        return 1;
    }

    uint32_t k = 0x1505;
    for (const char *p = name; *p; p++) k = k * 33 + (unsigned char)*p;
    for (const char *p = path; *p; p++) k = k * 33 + (unsigned char)*p;
    printf("You are out. Your code is ");
    for (unsigned i = 0; i < sizeof closing; i++) {
        putchar(closing[i] ^ (unsigned char)(k >> 11));
        k = k * 1103515245u + 12345u;
    }
    putchar('\n');
    return 0;
}
