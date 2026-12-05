package android.os;

public class Bundle {
    private String value;
    public Bundle() {}
    public void putString(String k, String v) { value = k + "=" + v; }
    public String getString(String k) { return value; }
}
