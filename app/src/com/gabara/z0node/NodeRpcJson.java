package com.gabara.z0node;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Strict, bounded pure-Java JSON reader for the z0d loopback RPC replies (WP2 D2 / F017). No
 * Android imports and no org.json, so it is host-testable.
 *
 * z0d serialises JSON with alphabetically sorted keys, so a substring search for a key picks
 * nested keys first (getinfo: finality.params.version before the top-level version; getstallreport:
 * anchors[].tip_age before the top-level tip_age). This class parses the reply into
 * LinkedHashMap / ArrayList / String / Long / Double / Boolean / null and exposes typed
 * extractors that read only the top-level fields of the RPC "result" object.
 *
 * Bounds: at most 1,048,576 characters, nesting depth 32, 200,000 values. Malformed input (bad
 * tokens, unescaped control characters, leading zeros, trailing text, unclosed strings/containers,
 * over-long input or excess nesting) throws IllegalArgumentException from {@link #parse}; the RPC
 * helpers turn every failure into null so stale samples are never kept.
 */
final class NodeRpcJson {
    private NodeRpcJson() {
    }

    static final int MAX_CHARS = 1_048_576;
    static final int MAX_DEPTH = 32;
    static final int MAX_VALUES = 200_000;

    /** Parse one JSON text. Returns Map / List / String / Long / Double / Boolean / null. */
    static Object parse(String text) {
        return parseWith(text, MAX_CHARS, MAX_DEPTH, MAX_VALUES);
    }

    /**
     * v3.2.0 Phase 1: the same strict parser with explicit bounds, used by {@link WatchRpcJson}
     * for the larger watch-only wallet RPC replies (get_transfers histories). The default
     * {@link #parse} keeps the original 1 MiB / depth 32 / 200,000 values bounds unchanged.
     */
    static Object parseWith(String text, int maxChars, int maxDepth, int maxValues) {
        if (text == null) throw new IllegalArgumentException("null JSON text");
        if (text.length() > maxChars) throw new IllegalArgumentException("JSON text too large");
        Parser p = new Parser(text, maxDepth, maxValues);
        p.ws();
        Object v = p.value(0);
        p.ws();
        if (p.i != p.n) throw new IllegalArgumentException("trailing text after JSON value");
        return v;
    }

    /**
     * The top-level "result" object of an RPC reply, or null when the body is malformed, the
     * top-level "error" member is present and not null, or "result" is not an object.
     */
    @SuppressWarnings("unchecked")
    static Map<String, Object> result(String body) {
        try {
            Object top = parse(body);
            if (!(top instanceof Map)) return null;
            Map<String, Object> m = (Map<String, Object>) top;
            if (m.containsKey("error") && m.get("error") != null) return null;
            Object r = m.get("result");
            if (!(r instanceof Map)) return null;
            return (Map<String, Object>) r;
        } catch (Throwable t) {
            return null;
        }
    }

    /** getinfo fields, top-level only: version, height, peers.count, peers.outbound. */
    static final class Info {
        public String version;
        /** Height, or -1 when missing / not an integral number >= 0. */
        public long height = -1;
        public Integer peersCount;
        public Integer peersOutbound;
        /**
         * v3.2.0 Phase 1: top-level result.tip (the node tip block id, 128 lowercase hex chars).
         * "" when missing or not a valid 128-hex block id (never a guessed or partial hash).
         */
        public String tip = "";

        public boolean ok() {
            return height >= 0;
        }
    }

    /** Parse a getinfo reply. Null when the body is malformed, an RPC error or not an object. */
    static Info parseInfo(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        Info info = new Info();
        Object v = r.get("version");
        if (v instanceof String) info.version = (String) v;
        Long h = integral(r.get("height"));
        if (h != null && h.longValue() >= 0) info.height = h.longValue();
        Object peers = r.get("peers");
        if (peers instanceof Map) {
            Map<?, ?> pm = (Map<?, ?>) peers;
            info.peersCount = toInt(integral(pm.get("count")));
            info.peersOutbound = toInt(integral(pm.get("outbound")));
        }
        Object tip = r.get("tip");
        if (tip instanceof String) {
            String t = ((String) tip).trim();
            if (WatchPolicy.isValidHash(t)) info.tip = t;
        }
        return info;
    }

    /** getstallreport fields, top-level only: tip_age, stalled, reasons, lanes. */
    static final class Stall {
        /** Top-level result.tip_age (seconds), or null when missing / negative / not integral. */
        public Long tipAge;
        /** Top-level result.stalled, or null when missing / not a boolean. */
        public Boolean stalled;
        public final List<String> reasons = new ArrayList<String>();
        public int lateLanes;
        public int laneCount;
        /** Families of the lanes reported late == true (display/diagnostics only). */
        public final List<String> lateLaneFamilies = new ArrayList<String>();

        public boolean ok() {
            return tipAge != null && stalled != null;
        }
    }

    /**
     * Parse a getstallreport reply. Null when the body is malformed, an RPC error or not an
     * object. Only the top-level result.tip_age / result.stalled are read: the per-anchor
     * "tip_age" values inside result.anchors are ignored.
     */
    static Stall parseStall(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        Stall st = new Stall();
        Long ta = integral(r.get("tip_age"));
        if (ta != null && ta.longValue() >= 0) st.tipAge = ta;
        Object s = r.get("stalled");
        if (s instanceof Boolean) st.stalled = (Boolean) s;
        Object rs = r.get("reasons");
        if (rs instanceof List) {
            for (Object o : (List<?>) rs) {
                if (o instanceof String) st.reasons.add((String) o);
            }
        }
        Object lanes = r.get("lanes");
        if (lanes instanceof List) {
            for (Object lo : (List<?>) lanes) {
                if (!(lo instanceof Map)) continue;
                Map<?, ?> lm = (Map<?, ?>) lo;
                st.laneCount++;
                if (Boolean.TRUE.equals(lm.get("late"))) {
                    st.lateLanes++;
                    Object fam = lm.get("family");
                    if (fam instanceof String) st.lateLaneFamilies.add((String) fam);
                }
            }
        }
        return st;
    }

    /** An integral JSON number (Long, or an integral finite Double) as Long, else null. */
    private static Long integral(Object o) {
        if (o instanceof Long) return (Long) o;
        if (o instanceof Integer) return Long.valueOf(((Integer) o).longValue());
        if (o instanceof Double) {
            double d = ((Double) o).doubleValue();
            if (!Double.isNaN(d) && !Double.isInfinite(d) && d == Math.floor(d) && Math.abs(d) <= 9.007199254740992E15) {
                return Long.valueOf((long) d);
            }
        }
        return null;
    }

    private static Integer toInt(Long v) {
        if (v == null) return null;
        long x = v.longValue();
        if (x > Integer.MAX_VALUE) return Integer.valueOf(Integer.MAX_VALUE);
        if (x < Integer.MIN_VALUE) return Integer.valueOf(Integer.MIN_VALUE);
        return Integer.valueOf((int) x);
    }

    private static final class Parser {
        final String s;
        final int maxDepth;
        final int maxValues;
        final int n;
        int i = 0;
        int values = 0;

        Parser(String s, int maxDepth, int maxValues) {
            this.maxDepth = maxDepth;
            this.maxValues = maxValues;
            this.s = s;
            this.n = s.length();
        }

        void ws() {
            while (i < n) {
                char c = s.charAt(i);
                if (c == ' ' || c == '\t' || c == '\n' || c == '\r') i++;
                else break;
            }
        }

        void count() {
            values++;
            if (values > maxValues) throw new IllegalArgumentException("JSON value limit exceeded");
        }

        Object value(int depth) {
            count();
            if (i >= n) throw new IllegalArgumentException("unexpected end of JSON");
            char c = s.charAt(i);
            switch (c) {
                case '{':
                    return object(depth);
                case '[':
                    return array(depth);
                case '"':
                    return string();
                case 't':
                    return literal("true", Boolean.TRUE);
                case 'f':
                    return literal("false", Boolean.FALSE);
                case 'n':
                    return literal("null", null);
                default:
                    if (c == '-' || (c >= '0' && c <= '9')) return number();
                    throw new IllegalArgumentException("unexpected character in JSON");
            }
        }

        Object literal(String word, Object v) {
            if (!s.startsWith(word, i)) throw new IllegalArgumentException("bad JSON literal");
            i += word.length();
            return v;
        }

        Map<String, Object> object(int depth) {
            if (depth + 1 > maxDepth) throw new IllegalArgumentException("JSON nesting too deep");
            i++; // {
            LinkedHashMap<String, Object> m = new LinkedHashMap<String, Object>();
            ws();
            if (i < n && s.charAt(i) == '}') {
                i++;
                return m;
            }
            for (;;) {
                ws();
                if (i >= n || s.charAt(i) != '"') throw new IllegalArgumentException("object key must be a string");
                count();
                String key = string();
                ws();
                if (i >= n || s.charAt(i) != ':') throw new IllegalArgumentException("missing ':' in object");
                i++;
                ws();
                Object v = value(depth + 1);
                m.put(key, v); // duplicate keys: last wins
                ws();
                if (i >= n) throw new IllegalArgumentException("unclosed object");
                char c = s.charAt(i++);
                if (c == ',') continue;
                if (c == '}') return m;
                throw new IllegalArgumentException("expected ',' or '}' in object");
            }
        }

        List<Object> array(int depth) {
            if (depth + 1 > maxDepth) throw new IllegalArgumentException("JSON nesting too deep");
            i++; // [
            ArrayList<Object> a = new ArrayList<Object>();
            ws();
            if (i < n && s.charAt(i) == ']') {
                i++;
                return a;
            }
            for (;;) {
                ws();
                a.add(value(depth + 1));
                ws();
                if (i >= n) throw new IllegalArgumentException("unclosed array");
                char c = s.charAt(i++);
                if (c == ',') continue;
                if (c == ']') return a;
                throw new IllegalArgumentException("expected ',' or ']' in array");
            }
        }

        String string() {
            i++; // opening quote
            StringBuilder sb = new StringBuilder();
            for (;;) {
                if (i >= n) throw new IllegalArgumentException("unclosed string");
                char c = s.charAt(i++);
                if (c == '"') return sb.toString();
                if (c < 0x20) throw new IllegalArgumentException("control character in string");
                if (c != '\\') {
                    sb.append(c);
                    continue;
                }
                if (i >= n) throw new IllegalArgumentException("unclosed escape");
                char e = s.charAt(i++);
                switch (e) {
                    case '"': sb.append('"'); break;
                    case '\\': sb.append('\\'); break;
                    case '/': sb.append('/'); break;
                    case 'b': sb.append('\b'); break;
                    case 'f': sb.append('\f'); break;
                    case 'n': sb.append('\n'); break;
                    case 'r': sb.append('\r'); break;
                    case 't': sb.append('\t'); break;
                    case 'u': {
                        if (i + 4 > n) throw new IllegalArgumentException("bad unicode escape");
                        int cp = 0;
                        for (int k = 0; k < 4; k++) {
                            int d = Character.digit(s.charAt(i + k), 16);
                            if (d < 0) throw new IllegalArgumentException("bad unicode escape");
                            cp = (cp << 4) | d;
                        }
                        i += 4;
                        sb.append((char) cp);
                        break;
                    }
                    default:
                        throw new IllegalArgumentException("bad string escape");
                }
            }
        }

        Object number() {
            int start = i;
            if (s.charAt(i) == '-') i++;
            if (i >= n) throw new IllegalArgumentException("bad number");
            char c = s.charAt(i);
            if (c == '0') {
                i++;
                if (i < n && isDigit(s.charAt(i))) throw new IllegalArgumentException("leading zero in number");
            } else if (c >= '1' && c <= '9') {
                i++;
                while (i < n && isDigit(s.charAt(i))) i++;
            } else {
                throw new IllegalArgumentException("bad number");
            }
            boolean isInt = true;
            if (i < n && s.charAt(i) == '.') {
                isInt = false;
                i++;
                int d0 = i;
                while (i < n && isDigit(s.charAt(i))) i++;
                if (i == d0) throw new IllegalArgumentException("bad fraction in number");
            }
            if (i < n && (s.charAt(i) == 'e' || s.charAt(i) == 'E')) {
                isInt = false;
                i++;
                if (i < n && (s.charAt(i) == '+' || s.charAt(i) == '-')) i++;
                int d0 = i;
                while (i < n && isDigit(s.charAt(i))) i++;
                if (i == d0) throw new IllegalArgumentException("bad exponent in number");
            }
            String tok = s.substring(start, i);
            if (isInt) {
                try {
                    return Long.valueOf(Long.parseLong(tok));
                } catch (NumberFormatException overflow) {
                    // fall through to a finite double for integers beyond the long range
                }
            }
            double d;
            try {
                d = Double.parseDouble(tok);
            } catch (NumberFormatException ex) {
                throw new IllegalArgumentException("bad number");
            }
            if (Double.isNaN(d) || Double.isInfinite(d)) throw new IllegalArgumentException("number out of range");
            return Double.valueOf(d);
        }

        static boolean isDigit(char c) {
            return c >= '0' && c <= '9';
        }
    }
}
