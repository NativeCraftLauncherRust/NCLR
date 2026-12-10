package dev.horizonlab.platform;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.zip.InflaterInputStream;

/**
 * The PNG files the headless client reads (the font's ascii.png, mod HUD textures) without
 * java.desktop: non-interlaced, 8-bit gray, RGB, palette, gray+alpha or RGBA to ARGB pixels.
 */
final class PngImage {
    final int width;
    final int height;
    private final int[] pixels;

    private PngImage(int width, int height, int[] pixels) {
        this.width = width;
        this.height = height;
        this.pixels = pixels;
    }

    int argb(int x, int y) {
        return pixels[y * width + x];
    }

    static PngImage read(InputStream in) throws IOException {
        byte[] data = in.readAllBytes();
        if (data.length < 8 || (data[0] & 0xff) != 0x89 || data[1] != 'P' || data[2] != 'N' || data[3] != 'G') {
            throw new IOException("not a PNG");
        }
        int pos = 8;
        int width = 0, height = 0, depth = 0, color = 0, interlace = 0;
        int[] palette = null;
        int[] paletteAlpha = null;
        var idat = new ByteArrayOutputStream();
        while (pos + 8 <= data.length) {
            int length = int32(data, pos);
            pos += 4;
            String type = new String(data, pos, 4, java.nio.charset.StandardCharsets.ISO_8859_1);
            pos += 4;
            if (length < 0 || pos + length + 4 > data.length) throw new IOException("truncated chunk");
            if (type.equals("IHDR")) {
                if (length < 13) throw new IOException("short header");
                width = int32(data, pos);
                height = int32(data, pos + 4);
                depth = data[pos + 8] & 0xff;
                color = data[pos + 9] & 0xff;
                if ((data[pos + 10] & 0xff) != 0 || (data[pos + 11] & 0xff) != 0) {
                    throw new IOException("unsupported compression");
                }
                interlace = data[pos + 12] & 0xff;
            } else if (type.equals("PLTE")) {
                int count = length / 3;
                palette = new int[count];
                for (int i = 0; i < count; i++) {
                    int at = pos + i * 3;
                    palette[i] = 0xff000000 | ((data[at] & 0xff) << 16)
                            | ((data[at + 1] & 0xff) << 8) | (data[at + 2] & 0xff);
                }
            } else if (type.equals("tRNS")) {
                if (color == 3) {
                    paletteAlpha = new int[length];
                    for (int i = 0; i < length; i++) paletteAlpha[i] = data[pos + i] & 0xff;
                }
            } else if (type.equals("IDAT")) {
                idat.write(data, pos, length);
            } else if (type.equals("IEND")) {
                break;
            }
            pos += length + 4;
        }
        boolean subByte = depth == 1 || depth == 2 || depth == 4;
        if (width <= 0 || height <= 0 || interlace != 0
                || !(depth == 8 || (subByte && (color == 0 || color == 3)))) {
            throw new IOException("unsupported PNG");
        }
        int channels = switch (color) {
            case 0 -> 1;
            case 2 -> 3;
            case 3 -> 1;
            case 4 -> 2;
            case 6 -> 4;
            default -> throw new IOException("unsupported colour type");
        };
        if (color == 3 && palette == null) throw new IOException("missing palette");
        int bits = channels * depth;
        int stride = (width * bits + 7) / 8;
        int bpp = Math.max(1, bits / 8);
        byte[] raw;
        try (var inflater = new InflaterInputStream(new ByteArrayInputStream(idat.toByteArray()))) {
            raw = inflater.readAllBytes();
        }
        if (raw.length < height * (stride + 1)) throw new IOException("short image data");
        byte[] line = new byte[stride];
        byte[] previous = new byte[stride];
        int[] pixels = new int[width * height];
        for (int y = 0; y < height; y++) {
            int filter = raw[y * (stride + 1)] & 0xff;
            int base = y * (stride + 1) + 1;
            for (int x = 0; x < stride; x++) {
                int value = raw[base + x] & 0xff;
                int left = x >= bpp ? (line[x - bpp] & 0xff) : 0;
                int up = y > 0 ? (previous[x] & 0xff) : 0;
                int upLeft = (y > 0 && x >= bpp) ? (previous[x - bpp] & 0xff) : 0;
                value += switch (filter) {
                    case 0 -> 0;
                    case 1 -> left;
                    case 2 -> up;
                    case 3 -> (left + up) >>> 1;
                    case 4 -> paeth(left, up, upLeft);
                    default -> throw new IOException("unknown filter");
                };
                line[x] = (byte) value;
            }
            int row = y * width;
            for (int x = 0; x < width; x++) {
                int r, g, b, a = 255;
                if (depth < 8) {
                    int bit = x * depth;
                    int shift = 8 - depth - (bit & 7);
                    int sample = (line[bit >>> 3] >>> shift) & ((1 << depth) - 1);
                    if (color == 3) {
                        if (sample >= palette.length) throw new IOException("palette index");
                        int argb = palette[sample];
                        r = (argb >> 16) & 0xff;
                        g = (argb >> 8) & 0xff;
                        b = argb & 0xff;
                        if (paletteAlpha != null && sample < paletteAlpha.length) a = paletteAlpha[sample];
                    } else {
                        r = g = b = sample * 255 / ((1 << depth) - 1);
                    }
                } else {
                    int at = x * channels;
                    switch (color) {
                        case 0 -> r = g = b = line[at] & 0xff;
                        case 2 -> {
                            r = line[at] & 0xff;
                            g = line[at + 1] & 0xff;
                            b = line[at + 2] & 0xff;
                        }
                        case 3 -> {
                            int index = line[at] & 0xff;
                            if (index >= palette.length) throw new IOException("palette index");
                            int argb = palette[index];
                            r = (argb >> 16) & 0xff;
                            g = (argb >> 8) & 0xff;
                            b = argb & 0xff;
                            if (paletteAlpha != null && index < paletteAlpha.length) a = paletteAlpha[index];
                        }
                        case 4 -> {
                            r = g = b = line[at] & 0xff;
                            a = line[at + 1] & 0xff;
                        }
                        default -> {
                            r = line[at] & 0xff;
                            g = line[at + 1] & 0xff;
                            b = line[at + 2] & 0xff;
                            a = line[at + 3] & 0xff;
                        }
                    }
                }
                pixels[row + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
            byte[] swap = previous;
            previous = line;
            line = swap;
        }
        return new PngImage(width, height, pixels);
    }

    private static int int32(byte[] data, int at) {
        return ((data[at] & 0xff) << 24) | ((data[at + 1] & 0xff) << 16)
                | ((data[at + 2] & 0xff) << 8) | (data[at + 3] & 0xff);
    }

    private static int paeth(int a, int b, int c) {
        int p = a + b - c;
        int pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
        return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
    }
}

