import java.io.*;
import java.util.*;
import java.util.zip.*;

public class ZipGuest {
    static final String TEXT = "The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. The quick brown fox jumps over the lazy dog. ";

    public static String deflateRoundtrip() throws Exception {
        byte[] input = TEXT.getBytes("UTF-8");
        Deflater def = new Deflater();
        def.setInput(input);
        def.finish();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[7];
        while (!def.finished()) {
            int n = def.deflate(buf);
            out.write(buf, 0, n);
        }
        int totalIn = def.getTotalIn();
        int totalOut = def.getTotalOut();
        int adler = def.getAdler();
        def.end();
        byte[] compressed = out.toByteArray();
        Inflater inf = new Inflater();
        inf.setInput(compressed);
        ByteArrayOutputStream dec = new ByteArrayOutputStream();
        while (!inf.finished()) {
            int n = inf.inflate(buf);
            if (n == 0 && inf.needsInput()) break;
            dec.write(buf, 0, n);
        }
        String round = new String(dec.toByteArray(), "UTF-8");
        String info = round.equals(TEXT) + ":" + totalIn + ":" + adler + ":" + inf.getTotalOut() + ":" + inf.getAdler();
        inf.end();

        Deflater raw = new Deflater(Deflater.BEST_COMPRESSION, true);
        raw.setInput(input);
        raw.finish();
        ByteArrayOutputStream rawOut = new ByteArrayOutputStream();
        while (!raw.finished()) {
            int n = raw.deflate(buf);
            rawOut.write(buf, 0, n);
        }
        raw.end();
        Inflater rawInf = new Inflater(true);
        rawInf.setInput(rawOut.toByteArray());
        ByteArrayOutputStream rawDec = new ByteArrayOutputStream();
        while (!rawInf.finished()) {
            int n = rawInf.inflate(buf);
            if (n == 0 && rawInf.needsInput()) break;
            rawDec.write(buf, 0, n);
        }
        String rawRound = new String(rawDec.toByteArray(), "UTF-8");
        rawInf.end();
        return info + "|" + rawRound.equals(TEXT);
    }

    public static String fixedInflate() throws Exception {
        String zlib = "eJwLyUhVKCzNTM5WSCrKL89TSMuvUMgqzS0oVsgvSy1SKAFK5yRWVSqk5KfrKYSMKh5VPKqY2ooBR6VDHA==";
        String raw = "C8lIVSgszUzOVkgqyi/PU0jLr1DIKs0tKFbIL0stUigBSuckVlUqpOSn6ymEjCoeVTyqmNqKAQ==";
        String gzip = "H4sIAAAAAAAAEwvJSFUoLM1MzlZIKsovz1NIy69QyCrNLShWyC9LLVIoAUrnJFZVKqTkp+sphIwqHlU8qpjaigHmSmawhAMAAA==";
        byte[] zb = Base64.getDecoder().decode(zlib);
        Inflater inf = new Inflater();
        inf.setInput(zb);
        byte[] buf = new byte[64];
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        while (!inf.finished()) {
            int n = inf.inflate(buf);
            if (n == 0 && inf.needsInput()) break;
            out.write(buf, 0, n);
        }
        String a = new String(out.toByteArray(), "UTF-8");
        inf.end();
        byte[] rb = Base64.getDecoder().decode(raw);
        Inflater rinf = new Inflater(true);
        rinf.setInput(rb);
        ByteArrayOutputStream rout = new ByteArrayOutputStream();
        while (!rinf.finished()) {
            int n = rinf.inflate(buf);
            if (n == 0 && rinf.needsInput()) break;
            rout.write(buf, 0, n);
        }
        String b = new String(rout.toByteArray(), "UTF-8");
        rinf.end();
        byte[] gb = Base64.getDecoder().decode(gzip);
        GZIPInputStream gin = new GZIPInputStream(new ByteArrayInputStream(gb));
        ByteArrayOutputStream gout = new ByteArrayOutputStream();
        int n;
        while ((n = gin.read(buf)) > 0) gout.write(buf, 0, n);
        gin.close();
        String c = new String(gout.toByteArray(), "UTF-8");
        return a.equals(TEXT) + ":" + b.equals(TEXT) + ":" + c.equals(TEXT);
    }

    public static String gzipRoundtrip() throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        GZIPOutputStream gz = new GZIPOutputStream(out);
        gz.write(TEXT.getBytes("UTF-8"));
        gz.close();
        byte[] compressed = out.toByteArray();
        GZIPInputStream in = new GZIPInputStream(new ByteArrayInputStream(compressed));
        ByteArrayOutputStream dec = new ByteArrayOutputStream();
        byte[] buf = new byte[13];
        int n;
        while ((n = in.read(buf)) > 0) dec.write(buf, 0, n);
        in.close();
        String round = new String(dec.toByteArray(), "UTF-8");
        return String.valueOf(round.equals(TEXT));
    }

    public static String zipRoundtrip() throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ZipOutputStream zos = new ZipOutputStream(out);
        ZipEntry e1 = new ZipEntry("a.txt");
        zos.putNextEntry(e1);
        zos.write("hello".getBytes("UTF-8"));
        zos.closeEntry();
        ZipEntry e2 = new ZipEntry("dir/b.txt");
        e2.setMethod(ZipEntry.DEFLATED);
        zos.putNextEntry(e2);
        zos.write(TEXT.getBytes("UTF-8"));
        zos.closeEntry();
        zos.close();
        byte[] archive = out.toByteArray();
        ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(archive));
        StringBuilder sb = new StringBuilder();
        ZipEntry entry;
        byte[] buf = new byte[16];
        while ((entry = zis.getNextEntry()) != null) {
            ByteArrayOutputStream data = new ByteArrayOutputStream();
            int n;
            while ((n = zis.read(buf)) > 0) data.write(buf, 0, n);
            sb.append(entry.getName()).append('=').append(entry.isDirectory()).append(':')
              .append(new String(data.toByteArray(), "UTF-8")).append(';');
            zis.closeEntry();
        }
        zis.close();
        return sb.toString();
    }

    public static String main() throws Exception {
        return deflateRoundtrip() + "##" + fixedInflate() + "##" + gzipRoundtrip() + "##" + zipRoundtrip();
    }

    public static void main(String[] args) throws Exception {
        System.out.print(main());
    }
}
