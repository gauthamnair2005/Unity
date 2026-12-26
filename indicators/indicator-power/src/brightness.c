/*
 * Desktop brightness backend for Unity 7 Legacy indicator-power.
 * Uses org.gnome.SettingsDaemon.Power.Screen on the session D-Bus with
 * systemd-logind / sysfs backlight fallback, keeping two-way sync with
 * hardware brightness keys via the Changed signal.
 */

#include "brightness.h"

#include <gio/gio.h>
#include <math.h>
#include <stdlib.h>

enum
{
  PROP_0,
  PROP_PERCENTAGE,
  PROP_AUTO,
  PROP_AUTO_SUPPORTED,
  LAST_PROP
};

static GParamSpec * properties[LAST_PROP];

typedef struct
{
  GDBusConnection * session_bus;
  GDBusProxy * screen_proxy;
  guint signal_sub_id;
  guint poll_timer_id;
  double percentage;
  gboolean auto_brightness;
  gboolean auto_brightness_supported;
} IndicatorPowerBrightnessPrivate;

typedef IndicatorPowerBrightnessPrivate priv_t;

G_DEFINE_TYPE_WITH_PRIVATE (IndicatorPowerBrightness,
                            indicator_power_brightness,
                            G_TYPE_OBJECT)

#define get_priv(o) ((priv_t *) indicator_power_brightness_get_instance_private (o))

static double
read_sysfs_percentage (double fallback)
{
  GDir * dir = g_dir_open ("/sys/class/backlight", 0, NULL);
  if (!dir)
    return fallback;

  double result = fallback;
  const gchar * name;
  while ((name = g_dir_read_name (dir)) != NULL)
    {
      gchar * cur_path = g_build_filename ("/sys/class/backlight", name, "brightness", NULL);
      gchar * max_path = g_build_filename ("/sys/class/backlight", name, "max_brightness", NULL);
      gchar * cur_s = NULL;
      gchar * max_s = NULL;
      if (g_file_get_contents (cur_path, &cur_s, NULL, NULL) &&
          g_file_get_contents (max_path, &max_s, NULL, NULL))
        {
          gint64 cur = g_ascii_strtoll (g_strstrip (cur_s), NULL, 10);
          gint64 max = g_ascii_strtoll (g_strstrip (max_s), NULL, 10);
          if (max > 0)
            {
              result = CLAMP ((double) cur / (double) max, 0.05, 1.0);
              g_free (cur_s);
              g_free (max_s);
              g_free (cur_path);
              g_free (max_path);
              break;
            }
        }
      g_free (cur_s);
      g_free (max_s);
      g_free (cur_path);
      g_free (max_path);
    }

  g_dir_close (dir);
  return result;
}

static void
update_cached_percentage (IndicatorPowerBrightness * self, double pct)
{
  priv_t * p = get_priv (self);
  double clamped = CLAMP (pct, 0.05, 1.0);
  if (fabs (clamped - p->percentage) > 0.004)
    {
      p->percentage = clamped;
      g_object_notify_by_pspec (G_OBJECT (self), properties[PROP_PERCENTAGE]);
    }
}

static void
refresh_from_backend (IndicatorPowerBrightness * self)
{
  priv_t * p = get_priv (self);
  if (p->screen_proxy)
    {
      GError * err = NULL;
      GVariant * ret = g_dbus_proxy_call_sync (
        p->screen_proxy,
        "GetPercentage",
        NULL,
        G_DBUS_CALL_FLAGS_NONE,
        1500,
        NULL,
        &err);
      if (ret)
        {
          guint32 pct = 50;
          g_variant_get (ret, "(u)", &pct);
          g_variant_unref (ret);
          update_cached_percentage (self, (double) pct / 100.0);
          return;
        }
      if (err)
        g_error_free (err);
    }

  update_cached_percentage (self, read_sysfs_percentage (p->percentage));
}

static void
on_gsd_screen_signal (GDBusConnection * conn G_GNUC_UNUSED,
                      const gchar     * sender_name G_GNUC_UNUSED,
                      const gchar     * object_path G_GNUC_UNUSED,
                      const gchar     * interface_name G_GNUC_UNUSED,
                      const gchar     * signal_name,
                      GVariant        * parameters G_GNUC_UNUSED,
                      gpointer          user_data)
{
  if (g_strcmp0 (signal_name, "Changed") == 0)
    refresh_from_backend (INDICATOR_POWER_BRIGHTNESS (user_data));
}

static gboolean
on_poll_timeout (gpointer user_data)
{
  refresh_from_backend (INDICATOR_POWER_BRIGHTNESS (user_data));
  return G_SOURCE_CONTINUE;
}

static void
my_get_property (GObject    * o,
                 guint        property_id,
                 GValue     * value,
                 GParamSpec * pspec)
{
  IndicatorPowerBrightness * self = INDICATOR_POWER_BRIGHTNESS (o);
  priv_t * p = get_priv (self);

  switch (property_id)
    {
      case PROP_PERCENTAGE:
        g_value_set_double (value, indicator_power_brightness_get_percentage (self));
        break;
      case PROP_AUTO:
        g_value_set_boolean (value, p->auto_brightness);
        break;
      case PROP_AUTO_SUPPORTED:
        g_value_set_boolean (value, p->auto_brightness_supported);
        break;
      default:
        G_OBJECT_WARN_INVALID_PROPERTY_ID (o, property_id, pspec);
        break;
    }
}

static void
my_set_property (GObject      * o,
                 guint          property_id,
                 const GValue * value,
                 GParamSpec   * pspec)
{
  IndicatorPowerBrightness * self = INDICATOR_POWER_BRIGHTNESS (o);
  priv_t * p = get_priv (self);

  switch (property_id)
    {
      case PROP_PERCENTAGE:
        indicator_power_brightness_set_percentage (self, g_value_get_double (value));
        break;
      case PROP_AUTO:
        p->auto_brightness = g_value_get_boolean (value);
        break;
      default:
        G_OBJECT_WARN_INVALID_PROPERTY_ID (o, property_id, pspec);
        break;
    }
}

static void
my_dispose (GObject * o)
{
  IndicatorPowerBrightness * self = INDICATOR_POWER_BRIGHTNESS (o);
  priv_t * p = get_priv (self);

  if (p->poll_timer_id)
    {
      g_source_remove (p->poll_timer_id);
      p->poll_timer_id = 0;
    }

  if (p->signal_sub_id && p->session_bus)
    {
      g_dbus_connection_signal_unsubscribe (p->session_bus, p->signal_sub_id);
      p->signal_sub_id = 0;
    }

  g_clear_object (&p->screen_proxy);
  g_clear_object (&p->session_bus);

  G_OBJECT_CLASS (indicator_power_brightness_parent_class)->dispose (o);
}

static void
indicator_power_brightness_init (IndicatorPowerBrightness * self)
{
  priv_t * p = get_priv (self);
  GError * err = NULL;

  p->percentage = 0.5;
  p->auto_brightness = FALSE;
  p->auto_brightness_supported = FALSE;

  p->session_bus = g_bus_get_sync (G_BUS_TYPE_SESSION, NULL, &err);
  if (p->session_bus)
    {
      p->screen_proxy = g_dbus_proxy_new_sync (
        p->session_bus,
        G_DBUS_PROXY_FLAGS_DO_NOT_LOAD_PROPERTIES,
        NULL,
        "org.gnome.SettingsDaemon.Power",
        "/org/gnome/SettingsDaemon/Power",
        "org.gnome.SettingsDaemon.Power.Screen",
        NULL,
        NULL);

      p->signal_sub_id = g_dbus_connection_signal_subscribe (
        p->session_bus,
        "org.gnome.SettingsDaemon.Power",
        "org.gnome.SettingsDaemon.Power.Screen",
        "Changed",
        "/org/gnome/SettingsDaemon/Power",
        NULL,
        G_DBUS_SIGNAL_FLAGS_NONE,
        on_gsd_screen_signal,
        self,
        NULL);
    }
  else if (err)
    {
      g_warning ("indicator-power brightness: session bus unavailable: %s", err->message);
      g_error_free (err);
    }

  refresh_from_backend (self);
  p->poll_timer_id = g_timeout_add_seconds (5, on_poll_timeout, self);
}

static void
indicator_power_brightness_class_init (IndicatorPowerBrightnessClass * klass)
{
  GObjectClass * object_class = G_OBJECT_CLASS (klass);

  object_class->dispose = my_dispose;
  object_class->get_property = my_get_property;
  object_class->set_property = my_set_property;

  properties[PROP_PERCENTAGE] = g_param_spec_double (
    INDICATOR_POWER_BRIGHTNESS_PROP_PERCENTAGE,
    "Percentage",
    "Screen brightness percentage",
    0.0, 1.0, 0.5,
    G_PARAM_READWRITE | G_PARAM_STATIC_STRINGS);

  properties[PROP_AUTO] = g_param_spec_boolean (
    "auto-brightness",
    "Auto-Brightness",
    "Auto-Brightness",
    FALSE,
    G_PARAM_READWRITE | G_PARAM_STATIC_STRINGS);

  properties[PROP_AUTO_SUPPORTED] = g_param_spec_boolean (
    "auto-brightness-supported",
    "Auto-Brightness Supported",
    "Auto-Brightness Supported",
    FALSE,
    G_PARAM_READABLE | G_PARAM_STATIC_STRINGS);

  g_object_class_install_properties (object_class, LAST_PROP, properties);
}

IndicatorPowerBrightness *
indicator_power_brightness_new (void)
{
  return INDICATOR_POWER_BRIGHTNESS (g_object_new (INDICATOR_TYPE_POWER_BRIGHTNESS, NULL));
}

double
indicator_power_brightness_get_percentage (IndicatorPowerBrightness * self)
{
  g_return_val_if_fail (INDICATOR_IS_POWER_BRIGHTNESS (self), 0.5);
  return get_priv (self)->percentage;
}

void
indicator_power_brightness_set_percentage (IndicatorPowerBrightness * self,
                                           double                     percentage)
{
  g_return_if_fail (INDICATOR_IS_POWER_BRIGHTNESS (self));
  priv_t * p = get_priv (self);
  double clamped = CLAMP (percentage, 0.05, 1.0);
  guint32 target_pct = (guint32) CLAMP ((gint64) (clamped * 100.0 + 0.5), 5, 100);

  if (p->screen_proxy)
    {
      GError * err = NULL;
      GVariant * ret = g_dbus_proxy_call_sync (
        p->screen_proxy,
        "SetPercentage",
        g_variant_new ("(u)", target_pct),
        G_DBUS_CALL_FLAGS_NONE,
        2000,
        NULL,
        &err);
      if (ret)
        {
          guint32 actual = target_pct;
          g_variant_get (ret, "(u)", &actual);
          g_variant_unref (ret);
          update_cached_percentage (self, (double) actual / 100.0);
          return;
        }
      if (err)
        {
          g_warning ("indicator-power SetPercentage failed: %s", err->message);
          g_error_free (err);
        }
    }

  /* Fallback via systemd-logind SetBrightness */
  GDir * dir = g_dir_open ("/sys/class/backlight", 0, NULL);
  if (dir)
    {
      const gchar * dev = g_dir_read_name (dir);
      if (dev)
        {
          gchar * max_path = g_build_filename ("/sys/class/backlight", dev, "max_brightness", NULL);
          gchar * max_s = NULL;
          if (g_file_get_contents (max_path, &max_s, NULL, NULL))
            {
              gint64 max = g_ascii_strtoll (g_strstrip (max_s), NULL, 10);
              if (max > 0)
                {
                  guint32 val = (guint32) ((double) max * clamped + 0.5);
                  GDBusConnection * sysbus = g_bus_get_sync (G_BUS_TYPE_SYSTEM, NULL, NULL);
                  if (sysbus)
                    {
                      GVariant * r = g_dbus_connection_call_sync (
                        sysbus,
                        "org.freedesktop.login1",
                        "/org/freedesktop/login1/session/auto",
                        "org.freedesktop.login1.Session",
                        "SetBrightness",
                        g_variant_new ("(ssu)", "backlight", dev, val),
                        NULL,
                        G_DBUS_CALL_FLAGS_NONE,
                        2000,
                        NULL,
                        NULL);
                      if (r)
                        g_variant_unref (r);
                      g_object_unref (sysbus);
                    }
                  update_cached_percentage (self, clamped);
                }
              g_free (max_s);
            }
          g_free (max_path);
        }
      g_dir_close (dir);
    }
}
