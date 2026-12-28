import java.io.*;
import java.text.*;
import java.util.*;

public class P1Guest {
    public static String main() throws Exception {
        StringBuilder out = new StringBuilder();
        StringReader sr = new StringReader("aé中b");
        sr.mark(10);
        char[] cbuf = new char[2];
        int r1 = sr.read(cbuf, 0, 2);
        String s1 = new String(cbuf, 0, r1);
        int r2 = sr.read(cbuf, 0, 2);
        String s2 = new String(cbuf, 0, r2);
        int r3 = sr.read(cbuf, 0, 2);
        sr.reset();
        int r4 = sr.read();
        out.append("sr=").append(r1).append(":").append(s1).append(",")
                .append(r2).append(":").append(s2).append(",").append(r3).append(",")
                .append(r4).append("|");

        BufferedReader br = new BufferedReader(new StringReader("aé中bX\nsecond\r\nthird"));
        br.mark(100);
        char[] b1 = new char[2];
        int br1 = br.read(b1, 0, 2);
        long sk = br.skip(1);
        int brChar = br.read();
        String tail = br.readLine();
        br.reset();
        String l1 = br.readLine();
        String l2 = br.readLine();
        String l3 = br.readLine();
        String l4 = br.readLine();
        out.append("br=").append(br1).append(":").append(new String(b1)).append(",")
                .append(sk).append(",").append(brChar).append(",").append(tail).append(",")
                .append(l1).append(",").append(l2).append(",").append(l3).append(",")
                .append(l4).append(",").append(br.markSupported()).append("|");

        BufferedReader br2 = new BufferedReader(new StringReader("é中"));
        char[] all = new char[2];
        int n = br2.read(all);
        out.append("br2=").append(n).append(":").append(new String(all)).append("|");

        BufferedReader br3 = new BufferedReader(new StringReader("é中"));
        char[] offbuf = new char[4];
        int n3 = br3.read(offbuf, 1, 2);
        out.append("br3=").append(n3).append(":").append(offbuf[1]).append(offbuf[2]).append("|");

        BufferedReader br4 = new BufferedReader(new StringReader("x\ry"));
        String cr1 = br4.readLine();
        String cr2 = br4.readLine();
        String cr3 = br4.readLine();
        out.append("br4=").append(cr1).append(",").append(cr2).append(",").append(cr3).append("|");

        Locale.setDefault(Locale.SIMPLIFIED_CHINESE);
        Date d = new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US).parse("2024-03-05 14:07:09");
        SimpleDateFormat f = new SimpleDateFormat("yyyy-MM-dd EEEE MMMM d a h:mm:ss");
        f.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("date=").append(f.format(d)).append("|");
        SimpleDateFormat f2 = new SimpleDateFormat("G yyyy MMM EEE a", Locale.CHINA);
        f2.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("date2=").append(f2.format(d)).append("|");
        SimpleDateFormat pf = new SimpleDateFormat("yyyy-MM-dd EEEE MMMM d a");
        pf.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("parse=").append(pf.parse("2024-03-05 星期二 三月 5 下午").getTime()).append("|");
        DateFormat df = DateFormat.getDateInstance();
        df.setTimeZone(TimeZone.getTimeZone("UTC"));
        DateFormat tf = DateFormat.getTimeInstance();
        tf.setTimeZone(TimeZone.getTimeZone("UTC"));
        DateFormat dtf = DateFormat.getDateTimeInstance();
        dtf.setTimeZone(TimeZone.getTimeZone("UTC"));
        out.append("df=").append(df.format(d)).append(",").append(tf.format(d)).append(",")
                .append(dtf.format(d)).append("|");

        out.append("cur=").append(Currency.getInstance("CNY").getSymbol()).append(",")
                .append(Currency.getInstance("USD").getSymbol()).append(",")
                .append(Currency.getInstance("USD").getSymbol(Locale.US)).append(",")
                .append(Currency.getInstance("CNY").getSymbol(Locale.US)).append(",")
                .append(Currency.getInstance("JPY").getSymbol()).append(",")
                .append(Currency.getInstance(Locale.CHINA).getCurrencyCode()).append(",")
                .append(Currency.getInstance("CNY").getDisplayName()).append("|");
        out.append("nf=").append(NumberFormat.getCurrencyInstance().format(1234.5)).append(",")
                .append(NumberFormat.getCurrencyInstance(Locale.US).format(12.5)).append(",")
                .append(new DecimalFormatSymbols().getCurrencySymbol()).append("|");
        return out.toString();
    }

    public static void main(String[] args) throws Exception {
        System.out.println(main());
    }
}
