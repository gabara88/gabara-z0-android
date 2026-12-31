package org.json;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Minimal host-test stub of org.json.JSONObject (Android's platform copy is not on a plain JDK
 * classpath; tests/host only, never compiled into the APK). Only the methods AppUpdateManager
 * and WP4InstallGuardTest use are implemented, backed by a map.
 */
public class JSONObject {
    private final Map<String, Object> map = new LinkedHashMap<>();

    public JSONObject put(String key, Object value) {
        map.put(key, value);
        return this;
    }

    public boolean has(String key) {
        return map.containsKey(key);
    }

    public Object opt(String key) {
        return map.get(key);
    }

    public boolean optBoolean(String key, boolean fallback) {
        Object v = map.get(key);
        return v instanceof Boolean ? (Boolean) v : fallback;
    }

    public String optString(String key, String fallback) {
        Object v = map.get(key);
        return v == null ? fallback : String.valueOf(v);
    }

    public String optString(String key) {
        return optString(key, "");
    }

    @Override
    public String toString() {
        return map.toString();
    }
}
