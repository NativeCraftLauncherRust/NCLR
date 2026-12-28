import java.io.*;
import java.security.*;
import java.text.*;
import java.util.*;

public class P2Guest {
    static String zoneRow(String[][] rows, String id) {
        for (String[] row : rows) {
            if (row[0].equals(id)) {
                return String.join("|", row);
            }
        }
        return "missing:" + id;
    }

    static String hex(byte[] data) {
        StringBuilder out = new StringBuilder();
        for (byte b : data) {
            String part = Integer.toHexString(b & 0xff);
            if (part.length() == 1) {
                out.append('0');
            }
            out.append(part);
        }
        return out.toString();
    }

    public static String main() throws Exception {
        StringBuilder out = new StringBuilder();
        Locale.setDefault(Locale.US);

        MessageDigest md = MessageDigest.getInstance("SHA-224");
        out.append("md=").append(md.getDigestLength()).append(":")
                .append(hex(md.digest("abc".getBytes()))).append(":");
        md.update((byte) 'a');
        md.update("bc".getBytes());
        out.append(hex(md.digest())).append(":");
        md.reset();
        md.update("hello world".getBytes());
        out.append(hex(md.digest())).append("|");

        Locale[] availableLocales = Locale.getAvailableLocales();
        out.append("locales=").append(availableLocales.length).append(",");
        long localeHash = 0;
        for (Locale locale : availableLocales) {
            long h = 17;
            h = h * 31 + locale.toString().hashCode();
            h = h * 31 + locale.getLanguage().hashCode();
            h = h * 31 + locale.getCountry().hashCode();
            h = h * 31 + locale.getScript().hashCode();
            h = h * 31 + locale.getVariant().hashCode();
            h = h * 31 + locale.toLanguageTag().hashCode();
            localeHash += h;
        }
        out.append("lochash=").append(localeHash).append("|");
        Locale[] dfsLocales = DateFormatSymbols.getAvailableLocales();
        long dfsHash = 0;
        for (Locale locale : dfsLocales) {
            dfsHash += locale.toString().hashCode();
        }
        out.append("dfsloc=").append(dfsLocales.length).append(",").append(dfsHash).append("|");
        for (String tag : new String[] {
                "en-US", "zh-Hans-CN", "es-419", "be-TARASK", "hi-Latn", "to-Latn-TO",
                "und", "en-US-x-private", "de-DE-1996", "ja-JP-u-ca-japanese-x-lvariant-JP"}) {
            Locale locale = Locale.forLanguageTag(tag);
            out.append("tag=").append(tag).append(":").append(locale.toString()).append(",")
                    .append(locale.getLanguage()).append(",").append(locale.getCountry()).append(",")
                    .append(locale.getScript()).append(",").append(locale.getVariant()).append(",")
                    .append(locale.toLanguageTag()).append("|");
        }

        DateFormatSymbols sym = DateFormatSymbols.getInstance(Locale.US);
        out.append("sym=").append(sym.getMonths()[0]).append(",")
                .append(sym.getShortMonths()[2]).append(",")
                .append(sym.getWeekdays()[1]).append(",")
                .append(sym.getShortWeekdays()[7]).append(",")
                .append(sym.getAmPmStrings()[0]).append(",")
                .append(sym.getAmPmStrings()[1]).append(",")
                .append(sym.getEras()[0]).append(",")
                .append(sym.getEras()[1]).append(",")
                .append(sym.getLocalPatternChars()).append(",")
                .append(sym.getAvailableLocales().length > 0).append("|");

        boolean hasUS = false;
        for (Locale available : DateFormatSymbols.getAvailableLocales()) {
            if (available.equals(Locale.US)) {
                hasUS = true;
            }
        }
        out.append("avail=").append(DateFormatSymbols.getAvailableLocales().length > 0).append(",")
                .append(hasUS).append("|");

        DateFormatSymbols symZh = new DateFormatSymbols(Locale.SIMPLIFIED_CHINESE);
        out.append("symzh=").append(symZh.getMonths()[0]).append(",")
                .append(symZh.getShortMonths()[0]).append(",")
                .append(symZh.getWeekdays()[1]).append(",")
                .append(symZh.getShortWeekdays()[1]).append(",")
                .append(symZh.getAmPmStrings()[0]).append(",")
                .append(symZh.getEras()[1]).append("|");

        String[][] zones = sym.getZoneStrings();
        out.append("zs=").append(zones.length).append(",")
                .append(zoneRow(zones, "Asia/Shanghai")).append(",")
                .append(zoneRow(zones, "America/New_York")).append(",")
                .append(zoneRow(zones, "UTC")).append(",")
                .append(zoneRow(zones, "GMT+08:00")).append("|");
        String[][] zonesZh = symZh.getZoneStrings();
        out.append("zszh=").append(zoneRow(zonesZh, "Asia/Shanghai")).append(",")
                .append(zoneRow(zonesZh, "America/New_York")).append(",")
                .append(zoneRow(zonesZh, "UTC")).append("|");
        String[][] zonesCopy = sym.getZoneStrings();
        zonesCopy[0][1] = "MUT";
        out.append("zscopy=").append(sym.getZoneStrings()[0][1].equals("MUT")).append("|");
        String[][] customZones = new String[][] {{"Test/Zone", "Long", "Short", "LongD", "ShortD", "LongG", "ShortG"}};
        sym.setZoneStrings(customZones);
        String[][] gotZones = sym.getZoneStrings();
        out.append("zsset=").append(gotZones.length).append(",").append(gotZones[0][0]).append(",")
                .append(gotZones[0][5]).append("|");

        DateFormatSymbols cloneSource = new DateFormatSymbols(Locale.US);
        DateFormatSymbols clone = (DateFormatSymbols) cloneSource.clone();
        String[] cloneMonths = clone.getMonths();
        cloneMonths[0] = "JANX";
        clone.setMonths(cloneMonths);
        out.append("clone=").append(cloneSource.getMonths()[0]).append(",")
                .append(clone.getMonths()[0]).append("|");

        Date d = new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US)
                .parse("2024-03-05 14:07:09");

        DateFormatSymbols custom = new DateFormatSymbols(Locale.US);
        String[] months = custom.getMonths();
        months[2] = "MARCHX";
        custom.setMonths(months);
        SimpleDateFormat customFormat = new SimpleDateFormat("MMMM yyyy", Locale.US);
        customFormat.setTimeZone(TimeZone.getTimeZone("UTC"));
        customFormat.setDateFormatSymbols(custom);
        out.append("custom=").append(customFormat.format(d)).append("|");
        DateFormatSymbols got = customFormat.getDateFormatSymbols();
        String[] gotMonths = got.getMonths();
        gotMonths[2] = "MARCHY";
        got.setMonths(gotMonths);
        out.append("copy=").append(customFormat.format(d)).append("|");
        out.append("customparse=").append(customFormat.parse("MARCHX 2024").getTime()).append("|");

        for (int style : new int[] {0, 1, 2, 3}) {
            DateFormat f = DateFormat.getDateInstance(style, Locale.US);
            f.setTimeZone(TimeZone.getTimeZone("UTC"));
            DateFormat t = DateFormat.getTimeInstance(style, Locale.US);
            t.setTimeZone(TimeZone.getTimeZone("UTC"));
            out.append("us").append(style).append("=").append(f.format(d)).append("|")
                    .append(t.format(d)).append(";");
        }
        DateFormat dt = DateFormat.getDateTimeInstance(DateFormat.LONG, DateFormat.SHORT, Locale.US);
        dt.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("dt=").append(dt.format(d)).append("|");
        DateFormat inst = DateFormat.getInstance();
        inst.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("inst=").append(inst.format(d)).append("|");

        for (int style : new int[] {0, 1, 2, 3}) {
            DateFormat f = DateFormat.getDateInstance(style, Locale.SIMPLIFIED_CHINESE);
            f.setTimeZone(TimeZone.getTimeZone("UTC"));
            DateFormat t = DateFormat.getTimeInstance(style, Locale.SIMPLIFIED_CHINESE);
            t.setTimeZone(TimeZone.getTimeZone("UTC"));
            out.append("zh").append(style).append("=").append(f.format(d)).append("|")
                    .append(t.format(d)).append(";");
        }
        DateFormat dtZh = DateFormat.getDateTimeInstance(DateFormat.FULL, DateFormat.FULL, Locale.SIMPLIFIED_CHINESE);
        dtZh.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("dtzh=").append(dtZh.format(d)).append("|");

        SimpleDateFormat fpFormat = new SimpleDateFormat("G yyyy-MM-dd HH:mm:ss", Locale.US);
        fpFormat.setTimeZone(TimeZone.getTimeZone("UTC"));
        StringBuffer sb = new StringBuffer("x");
        FieldPosition fp = new FieldPosition(1);
        fpFormat.format(d, sb, fp);
        out.append("fp=").append(sb).append(",").append(fp.getBeginIndex()).append(",")
                .append(fp.getEndIndex()).append(",").append(fp.getField()).append("|");
        FieldPosition fp2 = new FieldPosition(0);
        StringBuffer sb2 = new StringBuffer();
        fpFormat.format(d, sb2, fp2);
        out.append("fp2=").append(fp2.getBeginIndex()).append(",").append(fp2.getEndIndex()).append("|");
        FieldPosition fp3 = new FieldPosition(DateFormat.Field.MONTH);
        StringBuffer sb3 = new StringBuffer();
        fpFormat.format(d, sb3, fp3);
        out.append("fp3=").append(fp3.getField()).append(",").append(fp3.getBeginIndex()).append(",")
                .append(fp3.getEndIndex()).append(",").append(fp3.getFieldAttribute()).append("|");
        FieldPosition fp4 = new FieldPosition(10);
        StringBuffer sb4 = new StringBuffer();
        fpFormat.format(d, sb4, fp4);
        out.append("fp4=").append(fp4.getBeginIndex()).append(",").append(fp4.getEndIndex()).append("|");

        FieldPosition fa = new FieldPosition(2);
        fa.setBeginIndex(3);
        fa.setEndIndex(7);
        FieldPosition fb = new FieldPosition(2);
        fb.setBeginIndex(3);
        fb.setEndIndex(7);
        out.append("fpeq=").append(fa.equals(fb)).append(",").append(fa.hashCode()).append(",")
                .append(fa).append("|");
        out.append("fpa=").append(new FieldPosition(DateFormat.Field.MONTH)).append("|");

        ParsePosition pp = new ParsePosition(0);
        SimpleDateFormat parseFormat = new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US);
        parseFormat.setTimeZone(TimeZone.getTimeZone("UTC"));
        Date parsed = parseFormat.parse("2024-03-05 14:07:09", pp);
        out.append("pp=").append(parsed.getTime()).append(",").append(pp.getIndex()).append(",")
                .append(pp.getErrorIndex()).append("|");
        ParsePosition bad = new ParsePosition(0);
        Date badDate = parseFormat.parse("nope", bad);
        out.append("ppbad=").append(badDate).append(",").append(bad.getIndex()).append(",")
                .append(bad.getErrorIndex()).append("|");
        ParsePosition partial = new ParsePosition(0);
        SimpleDateFormat dateOnly = new SimpleDateFormat("yyyy-MM-dd", Locale.US);
        dateOnly.setTimeZone(TimeZone.getTimeZone("UTC"));
        Date partialDate = dateOnly.parse("2024-03-05xyz", partial);
        out.append("pppart=").append(partialDate.getTime()).append(",").append(partial.getIndex()).append(",")
                .append(partial.getErrorIndex()).append("|");
        out.append("ppstr=").append(new ParsePosition(3)).append("|");

        StringReader sr = new StringReader("abcdef");
        sr.read();
        sr.read();
        BufferedReader br = new BufferedReader(sr);
        out.append("brwrap=").append(br.readLine()).append("|");

        BufferedReader br2 = new BufferedReader(new StringReader("a\r\nb\rc\nd"));
        List<String> lines = br2.lines().toList();
        out.append("lines=").append(lines.size()).append(",");
        for (int i = 0; i < lines.size(); i++) {
            out.append(lines.get(i)).append(";");
        }
        out.append("|");

        BufferedReader br3 = new BufferedReader(new StringReader("x"));
        br3.read();
        out.append("ready=").append(br3.ready()).append("|");

        StringReader bounds = new StringReader("abc");
        char[] cbuf = new char[2];
        boolean offBad = false;
        try {
            bounds.read(cbuf, -1, 1);
        } catch (IndexOutOfBoundsException e) {
            offBad = true;
        }
        boolean lenBad = false;
        try {
            bounds.read(cbuf, 1, 2);
        } catch (IndexOutOfBoundsException e) {
            lenBad = true;
        }
        int zero = bounds.read(cbuf, 0, 0);
        out.append("bounds=").append(offBad).append(",").append(lenBad).append(",").append(zero).append("|");

        return out.toString();
    }

    public static void main(String[] args) throws Exception {
        System.out.println(main());
    }
}
