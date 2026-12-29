/*
 * Unity 7.8 Unified Control Center & Clock/Notification Panel Indicator
 * Native libindicator3 module exposing two sleek entries on the Chameleon Top Panel:
 *   1. Control Center pill (composite white monochrome Network + Volume + Battery SVG)
 *   2. Clock & Notifications pill (live Date/Time + unread badge)
 *
 * Clicking either entry invokes org.unity78.PanelShell over D-Bus to open the
 * corresponding MUA Chameleon Blurred Glass popup directly beneath the panel.
 */

#include <gio/gio.h>
#include <gtk/gtk.h>
#include <libindicator/indicator.h>
#include <libindicator/indicator-object.h>
#include <string.h>
#include <time.h>

#define PANEL_SHELL_BUS_NAME   "org.unity78.PanelShell"
#define PANEL_SHELL_OBJ_PATH   "/org/unity78/PanelShell"
#define PANEL_SHELL_IFACE      "org.unity78.PanelShell"

#define INDICATOR_CONTROL_CENTER_TYPE (indicator_control_center_get_type ())
#define INDICATOR_CONTROL_CENTER(obj) (G_TYPE_CHECK_INSTANCE_CAST ((obj), INDICATOR_CONTROL_CENTER_TYPE, IndicatorControlCenter))

typedef struct _IndicatorControlCenter      IndicatorControlCenter;
typedef struct _IndicatorControlCenterClass IndicatorControlCenterClass;

struct _IndicatorControlCenter
{
  IndicatorObject parent;

  IndicatorObjectEntry *weather_entry;
  IndicatorObjectEntry *cc_entry;
  IndicatorObjectEntry *clock_entry;
  IndicatorObjectEntry *peek_entry;

  GDBusConnection *bus;
  guint signal_sub_id;
  guint weather_sub_id;
  guint clock_timer_id;

  gchar *last_weather_svg;
  gchar *last_cc_svg;
  gchar *last_notif_svg;
  gchar *last_peek_svg;
};

struct _IndicatorControlCenterClass
{
  IndicatorObjectClass parent_class;
};

GType indicator_control_center_get_type (void);

INDICATOR_SET_VERSION
INDICATOR_SET_TYPE (INDICATOR_CONTROL_CENTER_TYPE)

G_DEFINE_TYPE (IndicatorControlCenter, indicator_control_center, INDICATOR_OBJECT_TYPE);

static GdkPixbuf *
load_svg_pixbuf (const gchar *path, gint target_h)
{
  if (!path || !*path || !g_file_test (path, G_FILE_TEST_EXISTS))
    return NULL;
  GError *err = NULL;
  GdkPixbuf *pb = gdk_pixbuf_new_from_file_at_scale (path, -1, target_h, TRUE, &err);
  if (err)
    {
      g_error_free (err);
      return NULL;
    }
  return pb;
}

static void
update_weather_entry (IndicatorControlCenter *self, const gchar *svg_path, const gchar *label_txt)
{
  if (!self->weather_entry)
    return;

  if (svg_path && *svg_path && g_file_test (svg_path, G_FILE_TEST_EXISTS))
    {
      GdkPixbuf *pb = load_svg_pixbuf (svg_path, 16);
      if (pb)
        {
          gtk_image_set_from_pixbuf (self->weather_entry->image, pb);
          gtk_widget_show (GTK_WIDGET (self->weather_entry->image));
          g_object_unref (pb);
          g_free (self->last_weather_svg);
          self->last_weather_svg = g_strdup (svg_path);
        }
    }
  else if (!self->last_weather_svg)
    {
      gtk_image_set_from_icon_name (self->weather_entry->image, "weather-few-clouds-symbolic", GTK_ICON_SIZE_MENU);
      gtk_image_set_pixel_size (self->weather_entry->image, 16);
      gtk_widget_show (GTK_WIDGET (self->weather_entry->image));
    }

  if (self->weather_entry->label)
    {
      const gchar *txt = (label_txt && *label_txt) ? label_txt : "--°";
      if (g_strcmp0 (gtk_label_get_text (self->weather_entry->label), txt) != 0)
        gtk_label_set_text (self->weather_entry->label, txt);
      gtk_widget_show (GTK_WIDGET (self->weather_entry->label));
    }
}

static void
on_weather_state_signal (GDBusConnection *conn G_GNUC_UNUSED,
                         const gchar     *sender G_GNUC_UNUSED,
                         const gchar     *object_path G_GNUC_UNUSED,
                         const gchar     *iface G_GNUC_UNUSED,
                         const gchar     *signal_name G_GNUC_UNUSED,
                         GVariant        *params,
                         gpointer         user_data)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (user_data);
  const gchar *wx_svg = NULL;
  const gchar *wx_lbl = NULL;
  g_variant_get (params, "(&s&s)", &wx_svg, &wx_lbl);
  update_weather_entry (self, wx_svg, wx_lbl);
}

static void
update_cc_image (IndicatorControlCenter *self, const gchar *svg_path)
{
  if (!self->cc_entry || !self->cc_entry->image)
    return;

  GdkPixbuf *pb = load_svg_pixbuf (svg_path, 18);
  if (pb)
    {
      gtk_image_set_from_pixbuf (self->cc_entry->image, pb);
      g_object_unref (pb);
      g_free (self->last_cc_svg);
      self->last_cc_svg = g_strdup (svg_path);
    }
  else if (!self->last_cc_svg)
    {
      gtk_image_set_from_icon_name (self->cc_entry->image, "preferences-system-symbolic", GTK_ICON_SIZE_MENU);
      gtk_image_set_pixel_size (self->cc_entry->image, 18);
    }
}

static void
update_notif_image (IndicatorControlCenter *self, const gchar *svg_path)
{
  if (!self->clock_entry || !self->clock_entry->image)
    return;

  if (svg_path && *svg_path && g_file_test (svg_path, G_FILE_TEST_EXISTS))
    {
      GdkPixbuf *pb = load_svg_pixbuf (svg_path, 16);
      if (pb)
        {
          gtk_image_set_from_pixbuf (self->clock_entry->image, pb);
          gtk_widget_show (GTK_WIDGET (self->clock_entry->image));
          g_object_unref (pb);
          g_free (self->last_notif_svg);
          self->last_notif_svg = g_strdup (svg_path);
          return;
        }
    }

  gtk_image_clear (self->clock_entry->image);
  gtk_widget_hide (GTK_WIDGET (self->clock_entry->image));
}

static void
update_peek_image (IndicatorControlCenter *self)
{
  if (!self->peek_entry || !self->peek_entry->image)
    return;

  const gchar *rt = g_get_user_runtime_dir ();
  gchar *peek_svg = g_build_filename (rt ? rt : "/tmp", "unity78-peek.svg", NULL);
  GdkPixbuf *pb = load_svg_pixbuf (peek_svg, 18);
  if (pb)
    {
      gtk_image_set_from_pixbuf (self->peek_entry->image, pb);
      g_object_unref (pb);
      g_free (self->last_peek_svg);
      self->last_peek_svg = g_strdup (peek_svg);
    }
  else if (!self->last_peek_svg)
    {
      /* Crisp 10x18 fallback peek edge bar before panel-shell emits its first SVG */
      GdkPixbuf *fb = gdk_pixbuf_new (GDK_COLORSPACE_RGB, TRUE, 8, 10, 18);
      if (fb)
        {
          gdk_pixbuf_fill (fb, 0x00000000);
          guchar *px = gdk_pixbuf_get_pixels (fb);
          gint rs = gdk_pixbuf_get_rowstride (fb);
          for (gint y = 2; y < 16; y++)
            {
              guchar *row = px + y * rs;
              /* Subtle left divider hairline at x=1 */
              row[1 * 4 + 0] = 0xFF;
              row[1 * 4 + 1] = 0xFF;
              row[1 * 4 + 2] = 0xFF;
              row[1 * 4 + 3] = 0x55;
              /* Subtle edge peek handle at x=5..8 */
              for (gint x = 5; x <= 8; x++)
                {
                  row[x * 4 + 0] = 0xFF;
                  row[x * 4 + 1] = 0xFF;
                  row[x * 4 + 2] = 0xFF;
                  row[x * 4 + 3] = 0x38;
                }
            }
          gtk_image_set_from_pixbuf (self->peek_entry->image, fb);
          g_object_unref (fb);
        }
    }
  g_free (peek_svg);
}

static gboolean
update_local_clock_cb (gpointer user_data)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (user_data);
  if (!self->clock_entry || !self->clock_entry->label)
    return G_SOURCE_CONTINUE;

  time_t now = time (NULL);
  struct tm lt;
  localtime_r (&now, &lt);

  gchar buf[64];
  strftime (buf, sizeof (buf), "%b %-d  %-I:%M %p", &lt);

  const gchar *cur = gtk_label_get_text (self->clock_entry->label);
  if (g_strcmp0 (cur, buf) != 0)
    gtk_label_set_text (self->clock_entry->label, buf);

  /* Also refresh composite pill svg if panel-shell updated it before D-Bus sync */
  if (!self->last_cc_svg)
    {
      const gchar *rt = g_get_user_runtime_dir ();
      gchar *def_svg = g_build_filename (rt ? rt : "/tmp", "unity78-cc-pill.svg", NULL);
      if (g_file_test (def_svg, G_FILE_TEST_EXISTS))
        update_cc_image (self, def_svg);
      g_free (def_svg);
    }

  return G_SOURCE_CONTINUE;
}

static void
on_panel_state_signal (GDBusConnection *conn G_GNUC_UNUSED,
                       const gchar     *sender G_GNUC_UNUSED,
                       const gchar     *object_path G_GNUC_UNUSED,
                       const gchar     *iface G_GNUC_UNUSED,
                       const gchar     *signal_name G_GNUC_UNUSED,
                       GVariant        *params,
                       gpointer         user_data)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (user_data);
  const gchar *cc_svg = NULL;
  const gchar *clock_str = NULL;
  const gchar *notif_svg = NULL;

  g_variant_get (params, "(&s&s&s)", &cc_svg, &clock_str, &notif_svg);

  if (cc_svg && *cc_svg)
    update_cc_image (self, cc_svg);

  if (clock_str && *clock_str && self->clock_entry && self->clock_entry->label)
    gtk_label_set_text (self->clock_entry->label, clock_str);

  update_notif_image (self, notif_svg);
  update_peek_image (self);
}

static void
call_panel_shell (IndicatorControlCenter *self, const gchar *method, GVariant *params)
{
  if (!self->bus)
    return;
  g_dbus_connection_call (self->bus,
                          PANEL_SHELL_BUS_NAME,
                          PANEL_SHELL_OBJ_PATH,
                          PANEL_SHELL_IFACE,
                          method,
                          params,
                          NULL,
                          G_DBUS_CALL_FLAGS_NONE,
                          2000,
                          NULL,
                          NULL,
                          NULL);
}

static GList *
cc_get_entries (IndicatorObject *io)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (io);
  GList *list = NULL;
  list = g_list_append (list, self->weather_entry);
  list = g_list_append (list, self->cc_entry);
  list = g_list_append (list, self->clock_entry);
  list = g_list_append (list, self->peek_entry);
  return list;
}

static guint
cc_get_location (IndicatorObject *io, IndicatorObjectEntry *entry)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (io);
  if (entry == self->weather_entry)
    return 0;
  if (entry == self->cc_entry)
    return 1;
  if (entry == self->clock_entry)
    return 2;
  return 3;
}

static void
cc_entry_activate (IndicatorObject *io, IndicatorObjectEntry *entry, guint timestamp G_GNUC_UNUSED)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (io);
  if (entry == self->weather_entry)
    call_panel_shell (self, "ToggleWeatherPopup", NULL);
  else if (entry == self->cc_entry)
    call_panel_shell (self, "ToggleControlCenter", NULL);
  else if (entry == self->clock_entry)
    call_panel_shell (self, "ToggleNotificationCenter", NULL);
  else if (entry == self->peek_entry)
    call_panel_shell (self, "ToggleShowDesktop", NULL);
}

static void
cc_entry_scrolled (IndicatorObject *io,
                   IndicatorObjectEntry *entry,
                   gint delta G_GNUC_UNUSED,
                   IndicatorScrollDirection direction)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (io);
  if (entry == self->cc_entry)
    {
      gint step = (direction == INDICATOR_OBJECT_SCROLL_UP ||
                   direction == INDICATOR_OBJECT_SCROLL_RIGHT) ? 5 : -5;
      call_panel_shell (self, "AdjustVolume", g_variant_new ("(i)", step));
    }
}

static void
indicator_control_center_dispose (GObject *obj)
{
  IndicatorControlCenter *self = INDICATOR_CONTROL_CENTER (obj);

  if (self->clock_timer_id)
    {
      g_source_remove (self->clock_timer_id);
      self->clock_timer_id = 0;
    }

  if (self->bus && self->signal_sub_id)
    {
      g_dbus_connection_signal_unsubscribe (self->bus, self->signal_sub_id);
      self->signal_sub_id = 0;
    }
  if (self->bus && self->weather_sub_id)
    {
      g_dbus_connection_signal_unsubscribe (self->bus, self->weather_sub_id);
      self->weather_sub_id = 0;
    }

  g_clear_object (&self->bus);
  g_clear_pointer (&self->last_weather_svg, g_free);
  g_clear_pointer (&self->last_cc_svg, g_free);
  g_clear_pointer (&self->last_notif_svg, g_free);
  g_clear_pointer (&self->last_peek_svg, g_free);

  G_OBJECT_CLASS (indicator_control_center_parent_class)->dispose (obj);
}

static void
indicator_control_center_class_init (IndicatorControlCenterClass *klass)
{
  GObjectClass *obj_class = G_OBJECT_CLASS (klass);
  IndicatorObjectClass *io_class = INDICATOR_OBJECT_CLASS (klass);

  obj_class->dispose = indicator_control_center_dispose;

  io_class->get_entries = cc_get_entries;
  io_class->get_location = cc_get_location;
  io_class->entry_activate = cc_entry_activate;
  io_class->entry_scrolled = cc_entry_scrolled;
}

static void
indicator_control_center_init (IndicatorControlCenter *self)
{
  const gchar *rt = g_get_user_runtime_dir ();
  gchar *default_cc_svg = g_build_filename (rt ? rt : "/tmp", "unity78-cc-pill.svg", NULL);

  /* Entry 0: Live Weather pill (icon + current temperature) */
  self->weather_entry = g_new0 (IndicatorObjectEntry, 1);
  self->weather_entry->parent_object = INDICATOR_OBJECT (self);
  self->weather_entry->name_hint = "unity78-popup-weather";
  self->weather_entry->accessible_desc = "Weather";
  self->weather_entry->image = GTK_IMAGE (gtk_image_new ());
  g_object_ref_sink (self->weather_entry->image);
  self->weather_entry->label = GTK_LABEL (gtk_label_new (""));
  g_object_ref_sink (self->weather_entry->label);
  {
    gchar *wx_svg = g_build_filename (rt ? rt : "/tmp", "unity78-weather.svg", NULL);
    gchar *wx_txt_path = g_build_filename (rt ? rt : "/tmp", "unity78-weather.txt", NULL);
    gchar *wx_txt = NULL;
    if (g_file_get_contents (wx_txt_path, &wx_txt, NULL, NULL) && wx_txt)
      g_strstrip (wx_txt);
    update_weather_entry (self, wx_svg, wx_txt);
    g_free (wx_svg);
    g_free (wx_txt_path);
    g_free (wx_txt);
  }

  /* Entry 1: Unified Control Center pill (Network + Volume + Battery) */
  self->cc_entry = g_new0 (IndicatorObjectEntry, 1);
  self->cc_entry->parent_object = INDICATOR_OBJECT (self);
  self->cc_entry->name_hint = "unity78-popup-control-center";
  self->cc_entry->accessible_desc = "Control Center";
  self->cc_entry->image = GTK_IMAGE (gtk_image_new ());
  g_object_ref_sink (self->cc_entry->image);
  gtk_widget_show (GTK_WIDGET (self->cc_entry->image));
  update_cc_image (self, default_cc_svg);
  g_free (default_cc_svg);

  /* Entry 2: Unified Clock & Notification Center pill */
  self->clock_entry = g_new0 (IndicatorObjectEntry, 1);
  self->clock_entry->parent_object = INDICATOR_OBJECT (self);
  self->clock_entry->name_hint = "unity78-popup-notifications";
  self->clock_entry->accessible_desc = "Clock and Notifications";
  self->clock_entry->label = GTK_LABEL (gtk_label_new (""));
  g_object_ref_sink (self->clock_entry->label);
  gtk_widget_show (GTK_WIDGET (self->clock_entry->label));
  self->clock_entry->image = GTK_IMAGE (gtk_image_new ());
  g_object_ref_sink (self->clock_entry->image);
  gtk_widget_hide (GTK_WIDGET (self->clock_entry->image));

  /* Entry 3: Top-right Show Desktop / Peek strip beside Date & Time */
  self->peek_entry = g_new0 (IndicatorObjectEntry, 1);
  self->peek_entry->parent_object = INDICATOR_OBJECT (self);
  self->peek_entry->name_hint = "unity78-popup-peek-desktop";
  self->peek_entry->accessible_desc = "Show Desktop";
  self->peek_entry->image = GTK_IMAGE (gtk_image_new ());
  g_object_ref_sink (self->peek_entry->image);
  gtk_widget_show (GTK_WIDGET (self->peek_entry->image));
  update_peek_image (self);

  update_local_clock_cb (self);
  self->clock_timer_id = g_timeout_add_seconds (1, update_local_clock_cb, self);

  GError *err = NULL;
  self->bus = g_bus_get_sync (G_BUS_TYPE_SESSION, NULL, &err);
  if (self->bus)
    {
      self->signal_sub_id = g_dbus_connection_signal_subscribe (
          self->bus,
          NULL,
          PANEL_SHELL_IFACE,
          "PanelStateChanged",
          PANEL_SHELL_OBJ_PATH,
          NULL,
          G_DBUS_SIGNAL_FLAGS_NONE,
          on_panel_state_signal,
          self,
          NULL);
      self->weather_sub_id = g_dbus_connection_signal_subscribe (
          self->bus,
          NULL,
          PANEL_SHELL_IFACE,
          "WeatherStateChanged",
          PANEL_SHELL_OBJ_PATH,
          NULL,
          G_DBUS_SIGNAL_FLAGS_NONE,
          on_weather_state_signal,
          self,
          NULL);
      call_panel_shell (self, "RequestStateSync", NULL);
    }
  else if (err)
    {
      g_warning ("libcontrolcenter: session bus unavailable: %s", err->message);
      g_error_free (err);
    }
}
