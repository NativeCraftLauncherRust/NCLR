package dev.horizonlab.platform;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.util.Map;

/** Sends a cropped resource texture with the first frame that draws it. */
final class HorizonImageOps {
    private HorizonImageOps() {}

    static String add(String texture, float u0, float u1, float v0, float v1,
                      Map<String, Integer> sent, JsonArray ops) {
        if (sent == null || texture == null || texture.startsWith(HorizonTextures.DYNAMIC_PREFIX)) {
            return null;
        }
        var id = net.minecraft.resources.Identifier.tryParse(texture);
        if (id == null) return null;
        java.awt.image.BufferedImage image;
        try (var in = HorizonImageOps.class.getClassLoader()
                .getResourceAsStream("assets/" + id.getNamespace() + "/" + id.getPath())) {
            if (in == null) return null;
            image = javax.imageio.ImageIO.read(in);
        } catch (java.io.IOException error) {
            return null;
        }
        if (image == null) return null;
        int width = image.getWidth(), height = image.getHeight();
        int x0 = clamp((int) Math.floor(Math.min(u0, u1) * width + 1e-4), width);
        int x1 = clamp((int) Math.ceil(Math.max(u0, u1) * width - 1e-4), width);
        int y0 = clamp((int) Math.floor(Math.min(v0, v1) * height + 1e-4), height);
        int y1 = clamp((int) Math.ceil(Math.max(v0, v1) * height - 1e-4), height);
        if (x1 <= x0 || y1 <= y0) {
            return null;
        }
        String key = "horizon:java/"
                + Integer.toUnsignedString((texture + "@" + x0 + "," + y0 + "," + x1 + "," + y1).hashCode(), 16)
                + "/" + (x1 - x0) + "x" + (y1 - y0);
        if (sent.containsKey(key)) {
            return key;
        }
        int w = x1 - x0, h = y1 - y0;
        byte[] crop = new byte[w * h * 4];
        for (int y = 0; y < h; y++) {
            for (int x = 0; x < w; x++) {
                int argb = image.getRGB(x0 + x, y0 + y);
                int to = (y * w + x) * 4;
                crop[to] = (byte) (argb >> 16);
                crop[to + 1] = (byte) (argb >> 8);
                crop[to + 2] = (byte) argb;
                crop[to + 3] = (byte) (argb >>> 24);
            }
        }
        var op = new JsonObject();
        op.addProperty("op", "image");
        op.addProperty("name", key);
        op.addProperty("width", w);
        op.addProperty("height", h);
        op.addProperty("rgba", java.util.Base64.getEncoder().encodeToString(crop));
        ops.add(op);
        sent.put(key, 1);
        return key;
    }

    private static int clamp(int value, int limit) {
        return Math.max(0, Math.min(limit, value));
    }
}
