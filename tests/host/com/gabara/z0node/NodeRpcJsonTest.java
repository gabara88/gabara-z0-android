package com.gabara.z0node;

import java.util.List;
import java.util.Map;

/**
 * Host tests for the strict pure-Java RPC JSON reader (NodeRpcJson, WP2 D2 / F017). The samples
 * are real-shaped z0d replies: alphabetically sorted keys with nested "tip_age" / "version" /
 * "height" members that appear BEFORE the top-level ones, exactly the layout substring parsing
 * picked wrongly. No Android imports. Run with tests/host/run_java_tests.sh.
 */
public class NodeRpcJsonTest {
    static int pass = 0, fail = 0;

    static void check(String name, boolean ok) {
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name);
        }
    }

    static void eq(String name, Object want, Object got) {
        boolean ok = want == null ? got == null : want.equals(got);
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name + " (want " + want + ", got " + got + ")");
        }
    }

    static boolean throwsIae(String text) {
        try {
            NodeRpcJson.parse(text);
            return false;
        } catch (IllegalArgumentException e) {
            return true;
        }
    }

    // Real-shaped getinfo: serde_json sorts keys, so anchors[] (with a nested height and
    // tip_age), finality.params.version and protocol_activations[].version come first.
    static final String GETINFO =
        "{\"id\":1,\"jsonrpc\":\"2.0\",\"result\":{\"anchors\":[{\"active\":true,\"height\":50400,\"id\":\"digibyte\",\"tip_age\":1234},{\"active\":true,\"id\":\"quantus\",\"tip_age\":1234}],"
        + "\"block_target_seconds\":30,\"epoch\":16,\"finality\":{\"params\":{\"version\":7},\"pinned\":{\"version\":7}},"
        + "\"genesis_time\":1797035400,\"height\":59700,\"mempool\":3,\"network\":\"z0-main\","
        + "\"peers\":{\"count\":4,\"inbound\":1,\"outbound\":3},\"protocol_activations\":[{\"height\":60480,\"version\":11}],"
        + "\"version\":\"3.0.1 (gdb20455)\"}}";

    // Real-shaped getstallreport: anchors[].tip_age (1234) comes before the top-level tip_age (42).
    static final String STALL =
        "{\"id\":1,\"jsonrpc\":\"2.0\",\"result\":{\"anchors\":[{\"active\":true,\"family\":\"sha256d\",\"id\":\"digibyte\",\"tip_age\":1234},{\"active\":true,\"id\":\"quantus\",\"tip_age\":null}],"
        + "\"lanes\":[{\"age\":3600,\"family\":\"sha256d\",\"late\":true},{\"age\":120,\"family\":\"quantus\",\"late\":true},{\"age\":20,\"family\":\"quantusqpow\",\"late\":false}],"
        + "\"reasons\":[\"sha256d: last block 3600 s ago, expected about every 90 s\",\"quantus: last block 120 s ago, expected about every 90 s\"],"
        + "\"stalled\":true,\"tip_age\":42}}";

    static void testParseInfoRealShaped() {
        NodeRpcJson.Info info = NodeRpcJson.parseInfo(GETINFO);
        check("real-shaped getinfo parses", info != null);
        eq("top-level version is the string, not finality.params.version", "3.0.1 (gdb20455)", info.version);
        eq("top-level height is 59700, not anchors[0].height 50400", 59700L, info.height);
        eq("peers.count", Integer.valueOf(4), info.peersCount);
        eq("peers.outbound", Integer.valueOf(3), info.peersOutbound);
        check("real-shaped getinfo ok()", info.ok());

        // A nested "error" string inside a valid result is NOT a top-level RPC error (A1).
        NodeRpcJson.Info nested = NodeRpcJson.parseInfo("{\"result\":{\"error\":\"inner warning\",\"height\":5,\"version\":\"x\"}}");
        check("nested error string does not reject a valid reply", nested != null && nested.ok() && nested.height == 5);
        check("null top-level error with a result is accepted", NodeRpcJson.parseInfo("{\"error\":null,\"result\":{\"height\":7}}") != null);
    }

    static void testParseInfoFailures() {
        NodeRpcJson.Info peersNull = NodeRpcJson.parseInfo("{\"result\":{\"height\":100,\"peers\":null,\"version\":\"3.0.1\"}}");
        check("getinfo peers:null parses", peersNull != null && peersNull.ok());
        eq("peers:null -> peersCount null", null, peersNull.peersCount);
        eq("peers:null -> peersOutbound null", null, peersNull.peersOutbound);
        eq("peers:null keeps the version", "3.0.1", peersNull.version);

        NodeRpcJson.Info noVersion = NodeRpcJson.parseInfo("{\"result\":{\"height\":100}}");
        check("version missing -> version null", noVersion != null && noVersion.version == null && noVersion.ok());

        NodeRpcJson.Info noHeight = NodeRpcJson.parseInfo("{\"result\":{\"version\":\"x\",\"peers\":{\"count\":1,\"outbound\":1}}}");
        check("height missing -> ok() false", noHeight != null && !noHeight.ok() && noHeight.height == -1);
        NodeRpcJson.Info strHeight = NodeRpcJson.parseInfo("{\"result\":{\"height\":\"59700\",\"version\":\"x\"}}");
        check("height string -> ok() false", strHeight != null && !strHeight.ok());
        NodeRpcJson.Info negHeight = NodeRpcJson.parseInfo("{\"result\":{\"height\":-1}}");
        check("negative height -> ok() false", negHeight != null && !negHeight.ok());
        NodeRpcJson.Info fracHeight = NodeRpcJson.parseInfo("{\"result\":{\"height\":12.5}}");
        check("fractional height -> ok() false", fracHeight != null && !fracHeight.ok());

        NodeRpcJson.Info partialPeers = NodeRpcJson.parseInfo("{\"result\":{\"height\":1,\"peers\":{\"count\":2}}}");
        check("peers.outbound missing -> null, count kept", partialPeers != null && partialPeers.ok() && partialPeers.peersCount == 2 && partialPeers.peersOutbound == null);

        check("top-level error string -> parseInfo null", NodeRpcJson.parseInfo("{\"error\":\"unauthorized\",\"result\":null}") == null);
        check("top-level error object -> parseInfo null", NodeRpcJson.parseInfo("{\"error\":{\"code\":-32000,\"message\":\"busy\"},\"result\":{\"height\":1}}") == null);
        check("malformed -> null", NodeRpcJson.parseInfo("{\"result\":{\"height\":1") == null);
        check("empty -> null", NodeRpcJson.parseInfo("") == null);
        check("null body -> null", NodeRpcJson.parseInfo(null) == null);
        check("{} -> null (no result object)", NodeRpcJson.parseInfo("{}") == null);
        check("result array -> null", NodeRpcJson.parseInfo("{\"result\":[]}") == null);
        check("result string -> null", NodeRpcJson.parseInfo("{\"result\":\"ok\"}") == null);
    }

    static void testParseStallRealShaped() {
        NodeRpcJson.Stall st = NodeRpcJson.parseStall(STALL);
        check("real-shaped getstallreport parses", st != null);
        eq("top-level tip_age is 42, NOT anchors[].tip_age 1234", Long.valueOf(42L), st.tipAge);
        eq("top-level stalled true", Boolean.TRUE, st.stalled);
        eq("lane count", 3, st.laneCount);
        eq("late lane count", 2, st.lateLanes);
        eq("reasons count", 2, st.reasons.size());
        check("reason text kept", st.reasons.get(0).startsWith("sha256d: last block 3600 s ago"));
        eq("late lane families", "[sha256d, quantus]", st.lateLaneFamilies.toString());
        check("real-shaped stall ok()", st.ok());

        NodeRpcJson.Stall tipNull = NodeRpcJson.parseStall("{\"result\":{\"anchors\":[{\"tip_age\":1234}],\"stalled\":false,\"tip_age\":null}}");
        check("top-level tip_age null -> tipAge null, stalled kept, ok() false", tipNull != null && tipNull.tipAge == null && Boolean.FALSE.equals(tipNull.stalled) && !tipNull.ok());
        NodeRpcJson.Stall stalledNull = NodeRpcJson.parseStall("{\"result\":{\"stalled\":null,\"tip_age\":5}}");
        check("stalled null -> stalled null, tipAge kept, ok() false", stalledNull != null && stalledNull.stalled == null && Long.valueOf(5L).equals(stalledNull.tipAge) && !stalledNull.ok());
        NodeRpcJson.Stall stalledStr = NodeRpcJson.parseStall("{\"result\":{\"stalled\":\"yes\",\"tip_age\":5}}");
        check("stalled string -> stalled null, ok() false", stalledStr != null && stalledStr.stalled == null && !stalledStr.ok());
        NodeRpcJson.Stall anchorsOnly = NodeRpcJson.parseStall("{\"result\":{\"anchors\":[{\"tip_age\":1234}],\"stalled\":false}}");
        check("anchors only (no top-level tip_age) -> tipAge null", anchorsOnly != null && anchorsOnly.tipAge == null && !anchorsOnly.ok());
        NodeRpcJson.Stall negTip = NodeRpcJson.parseStall("{\"result\":{\"stalled\":false,\"tip_age\":-1}}");
        check("negative top-level tip_age -> tipAge null", negTip != null && negTip.tipAge == null && !negTip.ok());
        NodeRpcJson.Stall noLanes = NodeRpcJson.parseStall("{\"result\":{\"stalled\":false,\"tip_age\":5}}");
        check("missing lanes/reasons are empty, not a failure", noLanes != null && noLanes.laneCount == 0 && noLanes.lateLanes == 0 && noLanes.reasons.isEmpty() && noLanes.ok());
        check("top-level error -> parseStall null", NodeRpcJson.parseStall("{\"error\":\"unauthorized\"}") == null);
        check("malformed stall -> null", NodeRpcJson.parseStall("{\"result\":{\"tip_age\":1,") == null);
        check("empty stall -> null", NodeRpcJson.parseStall("") == null);
        check("{} stall -> null", NodeRpcJson.parseStall("{}") == null);
    }

    static void testResult() {
        check("result returns the result object", NodeRpcJson.result("{\"result\":{\"a\":1}}") != null);
        check("result rejects a non-null top-level error", NodeRpcJson.result("{\"error\":\"boom\",\"result\":{\"a\":1}}") == null);
        check("result rejects a top-level error object", NodeRpcJson.result("{\"error\":{\"code\":1},\"result\":{\"a\":1}}") == null);
        check("result accepts error:null", NodeRpcJson.result("{\"error\":null,\"result\":{\"a\":1}}") != null);
        check("result rejects a non-object result", NodeRpcJson.result("{\"result\":[1,2]}") == null);
        check("result rejects malformed JSON", NodeRpcJson.result("{\"result\":") == null);
        check("result rejects trailing garbage", NodeRpcJson.result("{\"result\":{}} trailing") == null);
        check("result rejects an array top level", NodeRpcJson.result("[{\"result\":{}}]") == null);
    }

    @SuppressWarnings("unchecked")
    static void testParser() {
        eq("escape sequences and \\u unicode", "a\nb\t\"c\\d/eAé", NodeRpcJson.parse("\"a\\nb\\t\\\"c\\\\d\\/e\\u0041\\u00e9\""));
        eq("surrogate pair escape", "\uD83D\uDE00", NodeRpcJson.parse("\"\\uD83D\\uDE00\""));
        List<Object> nums = (List<Object>) NodeRpcJson.parse("[-5, 1.5, -1.5e3, 2E+2, 0, 12345678901234567890]");
        eq("negative integer is Long", Long.valueOf(-5L), nums.get(0));
        eq("fraction is Double", Double.valueOf(1.5), nums.get(1));
        eq("negative exponent", Double.valueOf(-1500.0), nums.get(2));
        eq("positive exponent", Double.valueOf(200.0), nums.get(3));
        eq("zero is Long", Long.valueOf(0L), nums.get(4));
        check("integer beyond long range becomes a finite Double", nums.get(5) instanceof Double && ((Double) nums.get(5)).doubleValue() == 1.2345678901234567E19);
        List<Object> nested = (List<Object>) NodeRpcJson.parse("[[1,2],[3,[4]]]");
        eq("nested arrays", "[[1, 2], [3, [4]]]", nested.toString());
        Map<String, Object> dup = (Map<String, Object>) NodeRpcJson.parse("{\"a\":1,\"b\":2,\"a\":3}");
        eq("duplicate keys: last wins", Long.valueOf(3L), dup.get("a"));
        eq("duplicate keys: other members kept", Long.valueOf(2L), dup.get("b"));
        eq("boolean and null literals", "[true, false, null]", NodeRpcJson.parse("[true, false, null]").toString());
        eq("whitespace around the value is allowed", Long.valueOf(1L), NodeRpcJson.parse("  \r\n\t 1 \n "));

        check("rejects trailing garbage", throwsIae("{\"a\":1} x"));
        check("rejects two top-level values", throwsIae("1 2"));
        check("rejects unclosed string", throwsIae("\"abc"));
        check("rejects unescaped control character in string", throwsIae("\"a\nb\""));
        check("rejects bad escape", throwsIae("\"a\\q\""));
        check("rejects bad unicode escape", throwsIae("\"\\u12G4\""));
        check("rejects short unicode escape", throwsIae("\"\\u12\""));
        check("rejects empty input", throwsIae(""));
        check("rejects null input", throwsIae(null));
        check("rejects unclosed object", throwsIae("{\"a\":1"));
        check("rejects unclosed array", throwsIae("[1,2"));
        check("rejects trailing comma in object", throwsIae("{\"a\":1,}"));
        check("rejects trailing comma in array", throwsIae("[1,]"));
        check("rejects single quotes", throwsIae("'a'"));
        check("rejects leading zero", throwsIae("01"));
        check("rejects leading plus", throwsIae("+1"));
        check("rejects bare fraction", throwsIae(".5"));
        check("rejects trailing dot", throwsIae("1."));
        check("rejects empty exponent", throwsIae("1e"));
        check("rejects NaN literal", throwsIae("NaN"));
        check("rejects bad literal", throwsIae("tru"));
        check("rejects non-string object key", throwsIae("{a:1}"));
        check("rejects missing colon", throwsIae("{\"a\" 1}"));
        check("rejects missing comma", throwsIae("[1 2]"));

        // Depth: 32 containers parse (the D1 limit); 33 and 40 are rejected.
        check("depth 32 parses", !throwsIae(nest(32, "1")));
        check("depth 33 is rejected", throwsIae(nest(33, "1")));
        check("depth 40 is rejected", throwsIae(nest(40, "1")));
        // Size: 1,048,576 chars allowed by the limit; 1,048,577 rejected.
        StringBuilder big = new StringBuilder("\"");
        while (big.length() < NodeRpcJson.MAX_CHARS) big.append('a');
        String okBig = big.substring(0, NodeRpcJson.MAX_CHARS - 1) + "\"";
        eq("input at the 1 MiB char limit parses", NodeRpcJson.MAX_CHARS - 2, String.valueOf(NodeRpcJson.parse(okBig)).length());
        check("input over the 1 MiB char limit is rejected", throwsIae(okBig + " "));
        // Value count: the array itself counts as one value; more than 200,000 are rejected.
        StringBuilder many = new StringBuilder("[");
        for (int i = 0; i < NodeRpcJson.MAX_VALUES - 1; i++) {
            if (i > 0) many.append(',');
            many.append('0');
        }
        many.append(']');
        check("200,000 values (the array plus 199,999 elements) parse", !throwsIae(many.toString()));
        check("200,001 values are rejected", throwsIae("[0," + many.substring(1)));
    }

    static String nest(int depth, String inner) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < depth; i++) sb.append('[');
        sb.append(inner);
        for (int i = 0; i < depth; i++) sb.append(']');
        return sb.toString();
    }

    public static void main(String[] args) {
        testParseInfoRealShaped();
        testParseInfoFailures();
        testParseStallRealShaped();
        testResult();
        testParser();
        System.out.println();
        System.out.println("NodeRpcJson tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
