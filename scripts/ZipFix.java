import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;

/** Rewrites a zip replacing '\' with '/' in entry names (aapt2 on Windows writes asset entries
 *  with backslashes, which Android's AssetManager cannot open). Usage: java ZipFix.java in.zip out.zip */
public class ZipFix {
    public static void main(String[] args) throws Exception {
        byte[] buf = new byte[1 << 16];
        try (ZipInputStream in = new ZipInputStream(new FileInputStream(args[0]));
             ZipOutputStream out = new ZipOutputStream(new FileOutputStream(args[1]))) {
            ZipEntry e;
            while ((e = in.getNextEntry()) != null) {
                String name = e.getName().replace('\\', '/');
                ZipEntry ne = new ZipEntry(name);
                ne.setTime(e.getTime());
                if (e.getMethod() == ZipEntry.STORED) {
                    ne.setMethod(ZipEntry.STORED);
                    ne.setSize(e.getSize());
                    ne.setCompressedSize(e.getCompressedSize());
                    ne.setCrc(e.getCrc());
                }
                out.putNextEntry(ne);
                int r;
                while ((r = in.read(buf)) > 0) out.write(buf, 0, r);
                out.closeEntry();
            }
        }
    }
}
