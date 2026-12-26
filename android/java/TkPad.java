package nz.ogilvie.twinkarumba;

import android.app.Activity;
import android.media.AudioManager;
import android.os.Build;
import android.provider.Settings;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;

import quad_native.QuadNative;

// Game controllers for Twin Karumba. miniquad only knows keyboard keys, so the
// controller is turned into player 2's keys (in 1-player mode every key set flies
// player 1): stick / D-pad = arrow keys, A / R1 / R2 = fire (right Ctrl),
// B / L1 / L2 = bomb (right Shift), X / Y = crane (/), Start = pause (P).
class TkPad implements View.OnGenericMotionListener {
    // Full screen with no status or navigation bar (a swipe shows them for a moment).
    static void immersive(Activity a) {
        if (Build.VERSION.SDK_INT >= 30) {
            android.view.WindowInsetsController c = a.getWindow().getInsetsController();
            if (c != null) {
                c.hide(android.view.WindowInsets.Type.systemBars());
                c.setSystemBarsBehavior(android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            a.getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    | View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN);
        }
    }

    /** Keys the phone itself should handle (volume), not the game. */
    static boolean systemKey(int keyCode) {
        return keyCode == KeyEvent.KEYCODE_VOLUME_UP || keyCode == KeyEvent.KEYCODE_VOLUME_DOWN
            || keyCode == KeyEvent.KEYCODE_VOLUME_MUTE;
    }

    /** Volume buttons set the media volume, which our sound plays on. */
    static void volumeKeys(Activity a) {
        a.setVolumeControlStream(AudioManager.STREAM_MUSIC);
    }

    static int remap(int keyCode) {
        switch (keyCode) {
            case KeyEvent.KEYCODE_BUTTON_A:
            case KeyEvent.KEYCODE_BUTTON_R1:
            case KeyEvent.KEYCODE_BUTTON_R2:
                return KeyEvent.KEYCODE_CTRL_RIGHT;
            case KeyEvent.KEYCODE_BUTTON_B:
            case KeyEvent.KEYCODE_BUTTON_L1:
            case KeyEvent.KEYCODE_BUTTON_L2:
                return KeyEvent.KEYCODE_SHIFT_RIGHT;
            case KeyEvent.KEYCODE_BUTTON_X:
            case KeyEvent.KEYCODE_BUTTON_Y:
                return KeyEvent.KEYCODE_SLASH;
            case KeyEvent.KEYCODE_BUTTON_START:
                return KeyEvent.KEYCODE_P;
            default:
                return keyCode;
        }
    }

    // The phone's name ("Glen's Pixel") for the high-score board, which takes the
    // owner's name from it, so nobody has to type on the phone's keyboard.
    static void saveDeviceName(Activity a) {
        String name = null;
        try {
            if (Build.VERSION.SDK_INT >= 25) {
                name = Settings.Global.getString(a.getContentResolver(), Settings.Global.DEVICE_NAME);
            }
            if (name == null) {
                name = Settings.Secure.getString(a.getContentResolver(), "bluetooth_name");
            }
            java.io.FileOutputStream out = new java.io.FileOutputStream(new java.io.File(a.getFilesDir(), "device-name.txt"));
            out.write((name == null ? "" : name).getBytes("UTF-8"));
            out.close();
        } catch (Exception e) {
            // no name: the board says PILOT
        }
    }

    /** Opens a web page (the hall of fame) in the phone's browser. */
    static void open(Activity a, String page) {
        try {
            a.startActivity(new android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(page)));
        } catch (Exception e) {
            // no browser: nothing to open it with
        }
    }

    // which keys the stick, hat and triggers hold down right now
    private boolean left, right, up, down, fire, bomb;

    private static void key(boolean was, boolean now, int code) {
        if (now && !was) QuadNative.surfaceOnKeyDown(code);
        if (!now && was) QuadNative.surfaceOnKeyUp(code);
    }

    @Override
    public boolean onGenericMotion(View v, MotionEvent e) {
        int src = e.getSource();
        if ((src & InputDevice.SOURCE_JOYSTICK) != InputDevice.SOURCE_JOYSTICK
                && (src & InputDevice.SOURCE_GAMEPAD) != InputDevice.SOURCE_GAMEPAD) {
            return false;
        }
        float x = e.getAxisValue(MotionEvent.AXIS_X) + e.getAxisValue(MotionEvent.AXIS_HAT_X);
        float y = e.getAxisValue(MotionEvent.AXIS_Y) + e.getAxisValue(MotionEvent.AXIS_HAT_Y);
        float rt = Math.max(e.getAxisValue(MotionEvent.AXIS_RTRIGGER), e.getAxisValue(MotionEvent.AXIS_GAS));
        float lt = Math.max(e.getAxisValue(MotionEvent.AXIS_LTRIGGER), e.getAxisValue(MotionEvent.AXIS_BRAKE));
        boolean l = x < -0.5f, r = x > 0.5f, u = y < -0.5f, d = y > 0.5f, f = rt > 0.5f, b = lt > 0.5f;
        key(left, l, KeyEvent.KEYCODE_DPAD_LEFT);
        key(right, r, KeyEvent.KEYCODE_DPAD_RIGHT);
        key(up, u, KeyEvent.KEYCODE_DPAD_UP);
        key(down, d, KeyEvent.KEYCODE_DPAD_DOWN);
        key(fire, f, KeyEvent.KEYCODE_CTRL_RIGHT);
        key(bomb, b, KeyEvent.KEYCODE_SHIFT_RIGHT);
        left = l; right = r; up = u; down = d; fire = f; bomb = b;
        return true;
    }
}
