//go:build linux && cgo

package desktop

/*
#cgo pkg-config: gtk+-3.0
#cgo !webkit2_41 pkg-config: webkit2gtk-4.0
#cgo webkit2_41 pkg-config: webkit2gtk-4.1
#include <gtk/gtk.h>
#include <webkit2/webkit2.h>

static gboolean allow_microphone(WebKitWebView *view, WebKitPermissionRequest *request, gpointer data)
{
    const char *uri = webkit_web_view_get_uri(view);
    if (!uri || !g_str_has_prefix(uri, "wails://wails/"))
        return FALSE;

    if (WEBKIT_IS_USER_MEDIA_PERMISSION_REQUEST(request)) {
        WebKitUserMediaPermissionRequest *media = WEBKIT_USER_MEDIA_PERMISSION_REQUEST(request);
        if (!webkit_user_media_permission_is_for_audio_device(media) ||
            webkit_user_media_permission_is_for_video_device(media) ||
            webkit_user_media_permission_is_for_display_device(media))
            return FALSE;
        g_object_set_data(G_OBJECT(view), "videron-microphone-allowed", GINT_TO_POINTER(TRUE));
    } else if (!WEBKIT_IS_DEVICE_INFO_PERMISSION_REQUEST(request) ||
               !g_object_get_data(G_OBJECT(view), "videron-microphone-allowed")) {
        return FALSE;
    }

    webkit_permission_request_allow(request);
    return TRUE;
}

static gboolean configure_webview(GSignalInvocationHint *hint, guint n_values, const GValue *values, gpointer data)
{
    GObject *object = g_value_get_object(values);
    if (!WEBKIT_IS_WEB_VIEW(object))
        return TRUE;

    WebKitWebView *view = WEBKIT_WEB_VIEW(object);
    WebKitWebContext *context = webkit_web_view_get_context(view);
    WebKitSecurityManager *security = webkit_web_context_get_security_manager(context);
    webkit_security_manager_register_uri_scheme_as_secure(security, "wails");
    webkit_settings_set_enable_media_stream(webkit_web_view_get_settings(view), TRUE);
    g_signal_connect(view, "permission-request", G_CALLBACK(allow_microphone), NULL);
    return FALSE;
}

static void enable_microphone(void)
{
    gpointer widget_class = g_type_class_ref(GTK_TYPE_WIDGET);
    guint signal = g_signal_lookup("parent-set", GTK_TYPE_WIDGET);
    if (signal)
        g_signal_add_emission_hook(signal, 0, configure_webview, NULL, NULL);
    g_type_class_unref(widget_class);
}
*/
import "C"

// EnableMicrophone configures the Wails WebView when GTK parents it, before
// Wails loads the embedded page. Wails does not expose this WebView directly.
func EnableMicrophone() { C.enable_microphone() }
