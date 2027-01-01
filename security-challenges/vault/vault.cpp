// SPOILER: source of C12, Vault door.
#include <cstdint>
#include <cstdio>

class Tumbler {
public:
    explicit Tumbler(uint32_t key) : key(key) {}
    virtual ~Tumbler() = default;
    virtual uint32_t turn(uint32_t x) const = 0;

protected:
    uint32_t key;
};

class Spin : public Tumbler {
public:
    using Tumbler::Tumbler;
    uint32_t turn(uint32_t x) const override { return x << key | x >> (32 - key); }
};

class Pin : public Tumbler {
public:
    using Tumbler::Tumbler;
    uint32_t turn(uint32_t x) const override { return x ^ key; }
};

class Spring : public Tumbler {
public:
    using Tumbler::Tumbler;
    uint32_t turn(uint32_t x) const override { return x + key; }
};

class Gear : public Tumbler {
public:
    using Tumbler::Tumbler;
    uint32_t turn(uint32_t x) const override { return x * key; }
};

#define OWN_FUNCTION [[gnu::noinline]]

class Vault {
public:
    OWN_FUNCTION Vault()
        : rack{new Gear(@GEAR@), new Pin(@PIN@), new Spin(@SPIN@), new Spring(@SPRING@)} {}

    OWN_FUNCTION bool open(const char *name, uint32_t left, uint32_t right) const
    {
        uint32_t want = measure(name);
        unsigned first = want % 4;
        return run(left, first) == want && run(right, first + 1) == (want ^ left);
    }

private:
    OWN_FUNCTION static uint32_t measure(const char *name)
    {
        uint32_t h = @SEED@;
        for (; *name; name++)
            h = h * 33 ^ static_cast<unsigned char>(*name);
        return h;
    }

    OWN_FUNCTION uint32_t run(uint32_t x, unsigned first) const
    {
        for (unsigned i = 0; i < 4; i++)
            x = rack[(first + i) % 4]->turn(x);
        return x;
    }

    Tumbler *rack[4];
};

// Eight hex digits at s, or false.
OWN_FUNCTION static bool read_hex(const char *s, uint32_t &out)
{
    out = 0;
    for (int i = 0; i < 8; i++) {
        unsigned char c = s[i];
        if (c >= '0' && c <= '9')
            c -= '0';
        else if (c >= 'A' && c <= 'F')
            c -= 'A' - 10;
        else
            return false;
        out = out << 4 | c;
    }
    return true;
}

int main(int argc, char **argv)
{
    uint32_t left, right;
    if (argc != 3) {
        puts("usage: vault NAME SERIAL\nA serial looks like 0123ABCD-4567EF89.");
        return 2;
    }
    const char *serial = argv[2];
    if (!read_hex(serial, left) || serial[8] != '-' || !read_hex(serial + 9, right) || serial[17]) {
        puts("That isn't a serial.");
        return 1;
    }
    Vault *vault = new Vault;
    if (!vault->open(argv[1], left, right)) {
        puts("The vault stays shut.");
        return 1;
    }
    printf("The vault opens. Welcome, %s.\n", argv[1]);
    return 0;
}
