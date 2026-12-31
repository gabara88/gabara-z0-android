package com.gabara.z0node;

/**
 * Host tests for the pure-Java WP3 helpers: MinerActive (F005 running-argv snapshot written
 * at spawn, F088 effective CPU workers under the Performance profile cap and the applied-cap
 * rule that records perf_cap only when the cap actually reduced the configured workers).
 * The pending-restart rule is shipped on the dashboard side (dashboard/src/main.rs
 * miner_restart_pending, Rust-tested); the unused Java copy was removed in the WP3 review.
 * No Android imports, no emulator. Run with tests/host/run_java_tests.sh.
 */
public class WP3HelpersTest {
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

    static final String ADDR_A = "z01aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    static void testWorkersCap() {
        eq("MinerActive: configured workers clamped low to 1", 1, MinerActive.configuredWorkers(0));
        eq("MinerActive: configured workers clamped high to 64", 64, MinerActive.configuredWorkers(500));
        eq("MinerActive: configured workers inside the range unchanged", 8, MinerActive.configuredWorkers(8));
        eq("MinerActive: no profile cap (0) keeps the configured workers", 8, MinerActive.effectiveWorkers(8, 0));
        eq("MinerActive: low profile caps 8 configured workers to 1", 1, MinerActive.effectiveWorkers(8, 1));
        eq("MinerActive: balanced profile caps 8 configured workers to 2", 2, MinerActive.effectiveWorkers(8, 2));
        eq("MinerActive: a cap above the configured value never raises it", 1, MinerActive.effectiveWorkers(1, 2));
        eq("MinerActive: a non-positive cap means no cap (same as perfMinerCap 0)", 8, MinerActive.effectiveWorkers(8, -5));
        eq("MinerActive: effective equals configured when the cap equals it", 2, MinerActive.effectiveWorkers(2, 2));
    }

    static void testAppliedCap() {
        // WP3 review fix (F088): perf_cap is recorded only when the profile cap really reduced
        // the configured workers (matching the stopped-state rule in main.rs).
        eq("MinerActive.appliedCap: low profile caps 8 configured workers to 1 -> cap 1 applied", 1, MinerActive.appliedCap(8, 1));
        eq("MinerActive.appliedCap: balanced profile caps 8 configured workers to 2 -> cap 2 applied", 2, MinerActive.appliedCap(8, 2));
        eq("MinerActive.appliedCap: low profile with 1 configured worker -> no cap applied", 0, MinerActive.appliedCap(1, 1));
        eq("MinerActive.appliedCap: balanced profile with 2 configured workers -> no cap applied", 0, MinerActive.appliedCap(2, 2));
        eq("MinerActive.appliedCap: a cap above the configured workers -> no cap applied", 0, MinerActive.appliedCap(1, 2));
        eq("MinerActive.appliedCap: no profile cap (0) -> no cap applied", 0, MinerActive.appliedCap(8, 0));
        eq("MinerActive.appliedCap: workers below the range clamp to 1 before the cap check", 0, MinerActive.appliedCap(0, 1));
    }

    static void testJson() {
        String j = MinerActive.json(ADDR_A, "https://pool.z0.network", "tab-a11", 8, 1, 1, "low", 22222L, 1798460738L);
        check("MinerActive.json: carries the saved address", j.contains("\"address\":\"" + ADDR_A + "\""));
        check("MinerActive.json: carries the configured workers", j.contains("\"cpu_workers\":8"));
        check("MinerActive.json: carries the effective workers", j.contains("\"effective_workers\":1"));
        check("MinerActive.json: carries the profile cap and name", j.contains("\"perf_cap\":1") && j.contains("\"perf_profile\":\"low\""));
        check("MinerActive.json: carries the pid and timestamp", j.contains("\"pid\":22222") && j.contains("\"at\":1798460738"));
        check("MinerActive.json: is one single-line JSON object", j.startsWith("{") && j.endsWith("}") && j.indexOf('\n') < 0);
        String plain = MinerActive.json(ADDR_A, "", "", 1, 1, 0, null, 0L, 5L);
        check("MinerActive.json: no cap/profile -> null", plain.contains("\"perf_cap\":null") && plain.contains("\"perf_profile\":null"));
        check("MinerActive.json: unknown pid -> null", plain.contains("\"pid\":null"));
        check("MinerActive.json: empty site/rig written as the defaults", plain.contains("\"pool_site\":\"https://pool.z0.network\"") && plain.contains("\"rig\":\"rig1\""));
        String esc = MinerActive.json("a\"b\\c\nd", "https://x", "r", 1, 1, 0, null, 1L, 1L);
        check("MinerActive.json: quotes, backslashes and newlines are escaped", esc.contains("\"address\":\"a\\\"b\\\\c\\nd\""));
        eq("MinerActive.jsonString: null is an empty JSON string", "\"\"", MinerActive.jsonString(null));
        eq("MinerActive.jsonString: control character escaped", "\"a\\u0001b\"", MinerActive.jsonString("a\u0001b"));
        // WP3 review fix (F088): a profile cap the configured workers already meet is not
        // recorded as a cap (appliedCap 0 -> perf_cap / perf_profile null in the active file).
        int cap0 = MinerActive.appliedCap(1, 1);
        String noCap = MinerActive.json(ADDR_A, "https://pool.z0.network", "rig1", 1, MinerActive.effectiveWorkers(1, cap0), cap0, cap0 > 0 ? "low" : null, 7L, 1L);
        check("MinerActive.json: a non-reducing profile cap is recorded as null (perf_cap/perf_profile)", cap0 == 0 && noCap.contains("\"perf_cap\":null") && noCap.contains("\"perf_profile\":null") && noCap.contains("\"effective_workers\":1"));
    }

    public static void main(String[] args) {
        eq("MinerActive: ADDR_A fixture shape (z01 + 2869 chars)", true, ADDR_A.startsWith("z01") && ADDR_A.length() == 2873);
        testWorkersCap();
        testAppliedCap();
        testJson();
        System.out.println();
        System.out.println("WP3Helpers tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
