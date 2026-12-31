package com.gabara.z0node;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.ImageFormat;
import android.hardware.Camera;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.NotFoundException;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.Result;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;

import java.util.EnumMap;
import java.util.List;
import java.util.Map;

/**
 * Optional QR camera scanner for the control panel (ZXing core 3.5.3, Apache-2.0).
 *
 * Uses the platform camera preview (NV21 frames) and decodes QR codes on a background camera
 * thread. Requested only when the user taps a "Scan QR" button; cancelling or denying the camera
 * permission leaves the rest of the app unchanged. Returns the decoded text via
 * {@link #EXTRA_TEXT}. No image is stored, saved or transmitted.
 */
public class QrScanActivity extends Activity implements SurfaceHolder.Callback {
    public static final String EXTRA_TEXT = "text";
    private static final int REQ_CAMERA = 31;

    private SurfaceView preview;
    private TextView hint;
    private HandlerThread camThread;
    private Handler camHandler;
    private volatile Camera camera;
    private volatile int frameW = 0, frameH = 0;
    private volatile boolean finished = false;
    /**
     * True while this activity is waiting on its own system prompt (the CAMERA permission dialog).
     * F038/F1: a self-launched prompt pauses this activity with isFinishing()==false, so onPause
     * must not report the app as backgrounded while it is open (no double lock on return).
     */
    private boolean selfNav = false;
    /**
     * True while this activity is paused because of that self-launched prompt. The permission
     * launch requested in onCreate is deferred until after the first onResume(), so onResume()
     * must not clear selfNav unconditionally: only a pause taken while selfNav was set (this
     * flag) ends the prompt window.
     */
    private boolean promptPaused = false;
    private final QRCodeReader reader = new QRCodeReader();
    private final Map<DecodeHintType, Object> hints = new EnumMap<>(DecodeHintType.class);

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        hints.put(DecodeHintType.TRY_HARDER, Boolean.TRUE);

        FrameLayout root = new FrameLayout(this);
        preview = new SurfaceView(this);
        root.addView(preview, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        LinearLayout bottom = new LinearLayout(this);
        bottom.setOrientation(LinearLayout.VERTICAL);
        bottom.setGravity(Gravity.CENTER_HORIZONTAL);
        bottom.setBackgroundColor(0xCC000000);
        int pad = (int) (10 * getResources().getDisplayMetrics().density);
        bottom.setPadding(pad, pad, pad, pad);
        hint = new TextView(this);
        hint.setText("Point the camera at a QR code.\nHold steady — long address QR codes need a close, sharp view.");
        hint.setTextColor(Color.WHITE);
        hint.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15);
        hint.setGravity(Gravity.CENTER);
        bottom.addView(hint);
        Button cancel = new Button(this);
        cancel.setText("Cancel");
        cancel.setAllCaps(false);
        cancel.setOnClickListener(v -> finishCancel());
        bottom.addView(cancel);
        FrameLayout.LayoutParams bp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        bp.gravity = Gravity.BOTTOM;
        root.addView(bottom, bp);
        setContentView(root);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            // F038/F1: the system permission dialog pauses this activity — mark it as
            // self-launched so the dashboard background lock does not fire while it is open.
            selfNav = true;
            try {
                requestPermissions(new String[]{Manifest.permission.CAMERA}, REQ_CAMERA);
            } catch (RuntimeException e) {
                selfNav = false;
                throw e;
            } catch (Error e) {
                selfNav = false;
                throw e;
            }
        } else {
            preview.getHolder().addCallback(this);
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        // R1 follow-up (finding 5): the CAMERA permission dialog is a system prompt. When it
        // actually paused the scanner (promptPaused), returning to the re-locking dashboard must
        // require the device credential again; when the permission was auto-answered without a
        // dialog (promptPaused == false) there was no prompt and nothing is reported.
        if (promptPaused) DashboardActivity.notePromptReauth();
        selfNav = false;
        promptPaused = false;
        if (requestCode != REQ_CAMERA) return;
        if (grantResults != null && grantResults.length > 0 && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
            preview.getHolder().addCallback(this);
        } else {
            hint.setText("Camera permission was not granted.\nQR scanning is optional — cancel and type the value instead.");
        }
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        camThread = new HandlerThread("z0-qr-cam");
        camThread.start();
        camHandler = new Handler(camThread.getLooper());
        camHandler.post(() -> openCamera(holder));
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        stopCamera();
    }

    @Override
    protected void onResume() {
        super.onResume();
        // F038/F1: only a pause caused by the self-launched permission prompt ends the prompt
        // window here. The first onResume after onCreate runs BEFORE that deferred prompt pauses
        // us, so clearing selfNav unconditionally would make the prompt's pause look like the
        // app being backgrounded.
        if (promptPaused) {
            promptPaused = false;
            selfNav = false;
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        stopCamera();
        if (selfNav) {
            // F038/F1: the camera permission dialog (this activity's own prompt) paused us: the
            // app was not backgrounded, so do not ask the dashboard to lock on return.
            promptPaused = true;
        } else if (!isFinishing() && !isChangingConfigurations()) {
            // F038: the app was left while the QR scanner is on top: the dashboard locks on return.
            DashboardActivity.noteAppBackgrounded();
        }
    }

    @Override
    protected void onDestroy() {
        finished = true;
        stopCamera();
        if (camThread != null) {
            try {
                camThread.quitSafely();
            } catch (Throwable ignored) {
            }
        }
        super.onDestroy();
    }

    private void stopCamera() {
        Handler h = camHandler;
        if (h != null) h.post(this::releaseCamera);
        else releaseCamera();
    }

    private void openCamera(SurfaceHolder holder) {
        try {
            if (finished) return;
            Camera c = Camera.open();
            if (c == null) throw new IllegalStateException("no camera");
            camera = c;
            Camera.CameraInfo info = new Camera.CameraInfo();
            Camera.getCameraInfo(0, info);
            Camera.Parameters p = c.getParameters();
            p.setPreviewFormat(ImageFormat.NV21);
            Camera.Size sz = pickSize(p.getSupportedPreviewSizes());
            if (sz != null) p.setPreviewSize(sz.width, sz.height);
            List<String> fm = p.getSupportedFocusModes();
            if (fm != null) {
                if (fm.contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE)) p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
                else if (fm.contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_VIDEO)) p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_VIDEO);
                else if (fm.contains(Camera.Parameters.FOCUS_MODE_AUTO)) p.setFocusMode(Camera.Parameters.FOCUS_MODE_AUTO);
            }
            c.setParameters(p);
            Camera.Size got = c.getParameters().getPreviewSize();
            frameW = got.width;
            frameH = got.height;
            int rot = displayRotationDegrees();
            int deg = info.facing == Camera.CameraInfo.CAMERA_FACING_FRONT
                    ? (info.orientation + rot) % 360
                    : (info.orientation - rot + 360) % 360;
            c.setDisplayOrientation(deg);
            c.setPreviewDisplay(holder);
            c.setPreviewCallback(this::onPreviewFrame);
            c.startPreview();
        } catch (Throwable t) {
            releaseCamera();
            final String msg = String.valueOf(t.getMessage());
            runOnUiThread(() -> {
                if (!finished) hint.setText("Could not start the camera: " + msg);
            });
        }
    }

    /** Prefer ~1080p preview (needed for the long bech32m address QRs) but nothing larger. */
    private static Camera.Size pickSize(List<Camera.Size> sizes) {
        if (sizes == null || sizes.isEmpty()) return null;
        long target = 1920L * 1080L;
        Camera.Size best = null;
        long bestScore = Long.MAX_VALUE;
        Camera.Size smallest = sizes.get(0);
        long smallestArea = Long.MAX_VALUE;
        Camera.Size largest = sizes.get(0);
        long largestArea = -1;
        for (Camera.Size s : sizes) {
            long area = (long) s.width * s.height;
            if (area < smallestArea) { smallestArea = area; smallest = s; }
            if (area > largestArea) { largestArea = area; largest = s; }
            if (area > 2100000L) continue;
            long score = Math.abs(area - target);
            if (score < bestScore) { bestScore = score; best = s; }
        }
        if (best != null) return best;
        return largestArea > 0 ? smallest : largest;
    }

    @SuppressWarnings("deprecation")
    private int displayRotationDegrees() {
        try {
            switch (getWindowManager().getDefaultDisplay().getRotation()) {
                case Surface.ROTATION_90: return 90;
                case Surface.ROTATION_180: return 180;
                case Surface.ROTATION_270: return 270;
                default: return 0;
            }
        } catch (Throwable t) {
            return 0;
        }
    }

    private void onPreviewFrame(byte[] data, Camera cam) {
        if (finished || data == null || frameW <= 0 || frameH <= 0) return;
        final int w = frameW, h = frameH;
        if (data.length < w * h) return;
        try {
            PlanarYUVLuminanceSource src = new PlanarYUVLuminanceSource(data, w, h, 0, 0, w, h, false);
            BinaryBitmap bmp = new BinaryBitmap(new HybridBinarizer(src));
            Result r = reader.decode(bmp, hints);
            final String text = r == null ? null : r.getText();
            if (text != null && !text.isEmpty()) {
                finished = true;
                runOnUiThread(() -> {
                    Intent out = new Intent();
                    out.putExtra(EXTRA_TEXT, text);
                    setResult(RESULT_OK, out);
                    finish();
                });
            }
        } catch (NotFoundException e) {
            // no QR code in this frame yet
        } catch (Throwable t) {
            // Checksum/Format errors on a blurry frame: keep scanning
        }
    }

    private void releaseCamera() {
        Camera c = camera;
        camera = null;
        if (c != null) {
            try {
                c.setPreviewCallback(null);
            } catch (Throwable ignored) {
            }
            try {
                c.stopPreview();
            } catch (Throwable ignored) {
            }
            try {
                c.release();
            } catch (Throwable ignored) {
            }
        }
    }

    private void finishCancel() {
        if (finished) return;
        finished = true;
        setResult(RESULT_CANCELED);
        finish();
    }

    @Override
    public void onBackPressed() {
        finishCancel();
    }
}
