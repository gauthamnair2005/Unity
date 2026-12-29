// -*- Mode: C++; indent-tabs-mode: nil; tab-width: 2 -*-
/*
 * Copyright (C) 2026 Unity 7.8 Project
 *
 * This program is free software: you can redistribute it and/or modify it
 * under the terms of the GNU General Public License version 3 as
 * published by the Free Software Foundation.
 */

#include "MetroInfoHub.h"
#include "config.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <ctime>
#include <fstream>
#include <sstream>

#include <glib.h>
#include <gtk/gtk.h>
#include <pango/pangocairo.h>

#include "unity-shared/CairoTexture.h"
#include "unity-shared/DashStyle.h"
#include "unity-shared/RawPixel.h"
#include "unity-shared/ThemeSettings.h"
#include "unity-shared/UBusMessages.h"
#include "unity-shared/UnitySettings.h"
#include "unity-shared/WindowManager.h"

namespace unity
{
namespace dash
{
namespace
{
const RawPixel HUB_WIDTH        = 248_em;
const RawPixel HUB_HEADER_H     =  42_em;
const RawPixel HUB_TILE_H       = 104_em;
const RawPixel HUB_TILE_GAP     =  12_em;
const RawPixel HUB_LEFT_PAD     =  12_em;
const double   HUB_TILE_RADIUS  =   6.0;

std::string ExtractJsonStringField(std::string const& json, std::string const& key)
{
  std::string needle = "\"" + key + "\"";
  auto pos = json.find(needle);
  if (pos == std::string::npos)
    return "";
  pos = json.find(':', pos + needle.size());
  if (pos == std::string::npos)
    return "";
  auto q1 = json.find('"', pos + 1);
  if (q1 == std::string::npos)
    return "";
  auto q2 = json.find('"', q1 + 1);
  if (q2 == std::string::npos)
    return "";
  return json.substr(q1 + 1, q2 - q1 - 1);
}

bool ExtractJsonNumberAfter(std::string const& json, size_t start_pos, std::string const& key, double& out_val)
{
  std::string needle = "\"" + key + "\"";
  auto pos = json.find(needle, start_pos);
  if (pos == std::string::npos)
    return false;
  pos = json.find(':', pos + needle.size());
  if (pos == std::string::npos)
    return false;
  pos++;
  while (pos < json.size() && (json[pos] == ' ' || json[pos] == '\t'))
    pos++;
  char* endptr = nullptr;
  double val = std::strtod(json.c_str() + pos, &endptr);
  if (endptr == json.c_str() + pos)
    return false;
  out_val = val;
  return true;
}

std::string WeatherCodeToText(int code)
{
  if (code == 0) return "Clear Sky";
  if (code <= 2) return "Partly Cloudy";
  if (code == 3) return "Overcast";
  if (code == 45 || code == 48) return "Foggy";
  if (code >= 51 && code <= 57) return "Drizzle";
  if (code >= 61 && code <= 67) return "Rain";
  if (code >= 71 && code <= 77) return "Snow";
  if (code >= 80 && code <= 82) return "Showers";
  if (code >= 95) return "Thunderstorm";
  return "Live Weather";
}

void DrawPangoText(cairo_t* cr,
                   std::string const& text,
                   double x,
                   double y,
                   double max_w,
                   double font_pt,
                   PangoWeight weight,
                   double r, double g, double b, double a)
{
  GdkScreen* screen = gdk_screen_get_default();
  PangoLayout* layout = pango_cairo_create_layout(cr);
  PangoFontDescription* desc = pango_font_description_from_string(theme::Settings::Get()->font().c_str());
  pango_font_description_set_weight(desc, weight);
  pango_font_description_set_size(desc, static_cast<int>(font_pt * PANGO_SCALE));
  pango_layout_set_font_description(layout, desc);
  pango_layout_set_ellipsize(layout, PANGO_ELLIPSIZE_END);
  pango_layout_set_width(layout, static_cast<int>(max_w * PANGO_SCALE));
  pango_layout_set_single_paragraph_mode(layout, TRUE);
  pango_layout_set_text(layout, text.c_str(), -1);

  PangoContext* pctx = pango_layout_get_context(layout);
  pango_cairo_context_set_font_options(pctx, gdk_screen_get_font_options(screen));
  pango_cairo_context_set_resolution(pctx, 96.0 * Settings::Instance().font_scaling());
  pango_layout_context_changed(layout);

  cairo_set_source_rgba(cr, r, g, b, a);
  cairo_move_to(cr, x, y);
  pango_cairo_show_layout(cr, layout);

  pango_font_description_free(desc);
  g_object_unref(layout);
}

} // anonymous namespace

NUX_IMPLEMENT_OBJECT_TYPE(MetroInfoHub);

MetroInfoHub::MetroInfoHub(NUX_FILE_LINE_DECL)
  : nux::View(NUX_FILE_LINE_PARAM)
  , scale(1.0)
  , hovered_tile_(-1)
  , textures_dirty_(true)
  , prev_cpu_total_(0)
  , prev_cpu_idle_(0)
  , sys_{0, 0, "0 / 0 GB", -1}
{
  SetAcceptKeyNavFocusOnMouseDown(false);
  SetAcceptKeyNavFocusOnMouseEnter(false);

  scale.changed.connect([this](double) {
    UpdateSize();
    textures_dirty_ = true;
    QueueDraw();
  });

  WindowManager::Default().average_color.changed.connect([this](nux::Color const&) {
    textures_dirty_ = true;
    QueueDraw();
  });

  mouse_move.connect(sigc::mem_fun(this, &MetroInfoHub::OnMouseMove));
  mouse_leave.connect(sigc::mem_fun(this, &MetroInfoHub::OnMouseLeave));
  mouse_click.connect(sigc::mem_fun(this, &MetroInfoHub::OnMouseClick));

  UpdateSize();
}

void MetroInfoHub::UpdateSize()
{
  int w = HUB_WIDTH.CP(scale()) + HUB_LEFT_PAD.CP(scale());
  int min_h = HUB_HEADER_H.CP(scale()) + NUM_TILES * HUB_TILE_H.CP(scale()) + (NUM_TILES + 1) * HUB_TILE_GAP.CP(scale());
  SetMinimumWidth(w);
  SetMaximumWidth(w);
  SetMinimumHeight(min_h);
}

MetroInfoHub::WeatherInfo MetroInfoHub::ReadWeatherInfo() const
{
  WeatherInfo info{"--°", "Tap to open Weather", "Weather"};

  // Primary: live Unity 7.8 weather cache JSON
  std::string cache_path = std::string(g_get_user_cache_dir()) + "/unity-7.8/weather-cache.json";
  gchar* contents = nullptr;
  gsize len = 0;
  if (g_file_get_contents(cache_path.c_str(), &contents, &len, nullptr) && contents)
  {
    std::string json(contents, len);
    g_free(contents);

    std::string loc = ExtractJsonStringField(json, "location");
    if (!loc.empty())
    {
      auto comma = loc.find(',');
      info.location = (comma != std::string::npos) ? loc.substr(0, comma) : loc;
    }

    auto cur_pos = json.find("\"current\"");
    if (cur_pos != std::string::npos)
    {
      double temp = 0.0, code = 0.0, hum = 0.0;
      if (ExtractJsonNumberAfter(json, cur_pos, "temperature_2m", temp))
      {
        char buf[32];
        std::snprintf(buf, sizeof(buf), "%d°C", static_cast<int>(std::round(temp)));
        info.temp = buf;
      }
      if (ExtractJsonNumberAfter(json, cur_pos, "weather_code", code))
      {
        info.condition = WeatherCodeToText(static_cast<int>(std::round(code)));
        if (ExtractJsonNumberAfter(json, cur_pos, "relative_humidity_2m", hum))
        {
          char hbuf[32];
          std::snprintf(hbuf, sizeof(hbuf), " • %d%%", static_cast<int>(std::round(hum)));
          info.condition += hbuf;
        }
      }
    }
    return info;
  }

  // Fallback: runtime panel weather label
  std::string rt_path = std::string(g_get_user_runtime_dir()) + "/unity78-weather.txt";
  if (g_file_get_contents(rt_path.c_str(), &contents, &len, nullptr) && contents)
  {
    std::string txt(contents, len);
    g_free(contents);
    while (!txt.empty() && (txt.back() == '\n' || txt.back() == '\r' || txt.back() == ' '))
      txt.pop_back();
    if (!txt.empty())
    {
      info.temp = txt;
      info.condition = "Live Weather";
    }
  }
  return info;
}

MetroInfoHub::SystemInfo MetroInfoHub::ReadSystemInfo()
{
  SystemInfo s{sys_.cpu_pct, 0, "0.0 / 0.0 GB", -1};

  // CPU from /proc/stat
  std::ifstream fstat("/proc/stat");
  std::string cpu_lbl;
  unsigned long long user = 0, nice = 0, system = 0, idle = 0, iowait = 0, irq = 0, softirq = 0, steal = 0;
  if (fstat >> cpu_lbl >> user >> nice >> system >> idle >> iowait >> irq >> softirq >> steal)
  {
    unsigned long long idle_all = idle + iowait;
    unsigned long long total = user + nice + system + idle_all + irq + softirq + steal;
    if (prev_cpu_total_ > 0 && total > prev_cpu_total_)
    {
      unsigned long long dtotal = total - prev_cpu_total_;
      unsigned long long didle = idle_all - prev_cpu_idle_;
      s.cpu_pct = std::max(0, std::min(100, static_cast<int>(std::round(100.0 * (dtotal - didle) / dtotal))));
    }
    else if (total > 0)
    {
      s.cpu_pct = std::max(0, std::min(100, static_cast<int>(std::round(100.0 * (total - idle_all) / total))));
    }
    prev_cpu_total_ = total;
    prev_cpu_idle_ = idle_all;
  }

  // Memory from /proc/meminfo
  std::ifstream fmem("/proc/meminfo");
  std::string line;
  unsigned long long mem_total_kb = 0, mem_avail_kb = 0;
  while (std::getline(fmem, line))
  {
    if (line.rfind("MemTotal:", 0) == 0)
      std::sscanf(line.c_str(), "MemTotal: %llu", &mem_total_kb);
    else if (line.rfind("MemAvailable:", 0) == 0)
      std::sscanf(line.c_str(), "MemAvailable: %llu", &mem_avail_kb);
    if (mem_total_kb && mem_avail_kb)
      break;
  }
  if (mem_total_kb > 0)
  {
    unsigned long long used_kb = (mem_total_kb > mem_avail_kb) ? (mem_total_kb - mem_avail_kb) : 0;
    s.mem_pct = std::max(0, std::min(100, static_cast<int>(std::round(100.0 * used_kb / mem_total_kb))));
    char mbuf[64];
    std::snprintf(mbuf, sizeof(mbuf), "%.1f / %.1f GB", used_kb / 1048576.0, mem_total_kb / 1048576.0);
    s.mem_text = mbuf;
  }

  // Optional battery percentage
  for (int b = 0; b <= 2; ++b)
  {
    char bpath[96];
    std::snprintf(bpath, sizeof(bpath), "/sys/class/power_supply/BAT%d/capacity", b);
    std::ifstream fbat(bpath);
    int pct = -1;
    if (fbat >> pct)
    {
      s.battery_pct = std::max(0, std::min(100, pct));
      break;
    }
  }

  return s;
}

void MetroInfoHub::Refresh()
{
  std::time_t now = std::time(nullptr);
  std::tm tm_now;
  localtime_r(&now, &tm_now);

  char tbuf[32];
  std::strftime(tbuf, sizeof(tbuf), "%H:%M", &tm_now);
  time_str_ = tbuf;

  char dbuf[64];
  std::strftime(dbuf, sizeof(dbuf), "%A, %b %d", &tm_now);
  date_str_ = dbuf;

  weather_ = ReadWeatherInfo();
  sys_ = ReadSystemInfo();

  textures_dirty_ = true;
  QueueDraw();
}

void MetroInfoHub::RebuildTextures()
{
  int w = std::max(1, HUB_WIDTH.CP(scale()));
  int hh = std::max(1, HUB_HEADER_H.CP(scale()));
  int th = std::max(1, HUB_TILE_H.CP(scale()));

  header_tex_.Adopt(RenderHeaderTexture(w, hh));
  for (int i = 0; i < NUM_TILES; ++i)
  {
    tile_normal_[i].Adopt(RenderTileTexture(i, false, w, th));
    tile_hover_[i].Adopt(RenderTileTexture(i, true, w, th));
  }
}

nux::BaseTexture* MetroInfoHub::RenderHeaderTexture(int w, int h)
{
  nux::CairoGraphics cg(CAIRO_FORMAT_ARGB32, w, h);
  cairo_surface_set_device_scale(cg.GetSurface(), scale(), scale());
  cairo_t* cr = cg.GetInternalContext();

  cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
  cairo_paint(cr);
  cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

  double uw = static_cast<double>(w) / scale();
  double uh = static_cast<double>(h) / scale();

  DrawPangoText(cr, "Live Hub", 2.0, std::max(0.0, uh - 26.0), uw - 4.0, 13.0, PANGO_WEIGHT_SEMIBOLD, 1.0, 1.0, 1.0, 0.96);
  return texture_from_cairo_graphics(cg);
}

nux::BaseTexture* MetroInfoHub::RenderTileTexture(int tile_index, bool hovered, int w, int h)
{
  nux::CairoGraphics cg(CAIRO_FORMAT_ARGB32, w, h);
  cairo_surface_set_device_scale(cg.GetSurface(), scale(), scale());
  cairo_t* cr = cg.GetInternalContext();

  double uw = static_cast<double>(w) / scale();
  double uh = static_cast<double>(h) / scale();

  cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
  cairo_paint(cr);
  cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

  auto const& ch = WindowManager::Default().average_color();
  double tr = 0.20, tg = 0.44, tb = 0.72;
  if (tile_index == 0)
  {
    // Clock tile: leans strongly into Chameleon accent
    tr = std::max(0.14, std::min(0.80, ch.red * 0.70 + 0.16));
    tg = std::max(0.18, std::min(0.80, ch.green * 0.70 + 0.20));
    tb = std::max(0.26, std::min(0.88, ch.blue * 0.70 + 0.34));
  }
  else if (tile_index == 1)
  {
    // Weather tile: cool atmospheric azure
    tr = 0.12 * 0.75 + ch.red * 0.25;
    tg = 0.44 * 0.75 + ch.green * 0.25;
    tb = 0.66 * 0.75 + ch.blue * 0.25;
  }
  else
  {
    // System tile: crisp telemetry emerald-teal
    tr = 0.12 * 0.75 + ch.red * 0.25;
    tg = 0.48 * 0.75 + ch.green * 0.25;
    tb = 0.40 * 0.75 + ch.blue * 0.25;
  }

  if (hovered)
  {
    tr = std::min(1.0, tr + 0.12);
    tg = std::min(1.0, tg + 0.12);
    tb = std::min(1.0, tb + 0.12);
  }

  cairo_pattern_t* grad = cairo_pattern_create_linear(0.0, 0.0, uw, uh);
  cairo_pattern_add_color_stop_rgba(grad, 0.0, tr * 1.18, tg * 1.18, tb * 1.18, hovered ? 0.62 : 0.46);
  cairo_pattern_add_color_stop_rgba(grad, 1.0, tr * 0.60, tg * 0.60, tb * 0.60, hovered ? 0.48 : 0.32);

  cg.DrawRoundedRectangle(cr, 1.0f, 0.5, 0.5, HUB_TILE_RADIUS, uw - 1.0, uh - 1.0, false);
  cairo_set_source(cr, grad);
  cairo_fill_preserve(cr);
  cairo_pattern_destroy(grad);

  // Subtle glass top sheen & left Metro stripe
  cairo_save(cr);
  cairo_clip_preserve(cr);
  cairo_pattern_t* sheen = cairo_pattern_create_linear(0.0, 0.0, 0.0, uh * 0.45);
  cairo_pattern_add_color_stop_rgba(sheen, 0.0, 1.0, 1.0, 1.0, hovered ? 0.18 : 0.10);
  cairo_pattern_add_color_stop_rgba(sheen, 1.0, 1.0, 1.0, 1.0, 0.0);
  cairo_set_source(cr, sheen);
  cairo_rectangle(cr, 0.0, 0.0, uw, uh * 0.45);
  cairo_fill(cr);
  cairo_pattern_destroy(sheen);

  cairo_set_source_rgba(cr, std::min(1.0, tr + 0.38), std::min(1.0, tg + 0.38), std::min(1.0, tb + 0.38), hovered ? 0.96 : 0.72);
  cairo_rectangle(cr, 0.0, 0.0, hovered ? 4.0 : 3.0, uh);
  cairo_fill(cr);
  cairo_restore(cr);

  // Crisp 1px outer border
  cairo_set_line_width(cr, hovered ? 1.5 : 1.0);
  cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, hovered ? 0.80 : 0.24);
  cairo_stroke(cr);

  // Content per live tile
  if (tile_index == 0)
  {
    // Live Clock & Date tile
    DrawPangoText(cr, time_str_, 16.0, 10.0, uw - 30.0, 26.0, PANGO_WEIGHT_LIGHT, 1.0, 1.0, 1.0, 0.98);
    DrawPangoText(cr, date_str_, 16.0, 56.0, uw - 30.0, 10.0, PANGO_WEIGHT_MEDIUM, 0.94, 0.97, 1.0, 0.86);
    DrawPangoText(cr, "Calendar", 16.0, uh - 22.0, uw - 30.0, 8.0, PANGO_WEIGHT_NORMAL, 1.0, 1.0, 1.0, 0.58);
  }
  else if (tile_index == 1)
  {
    // Live Weather tile
    DrawPangoText(cr, weather_.temp, 16.0, 12.0, uw - 30.0, 23.0, PANGO_WEIGHT_LIGHT, 1.0, 1.0, 1.0, 0.98);
    DrawPangoText(cr, weather_.condition, 16.0, 54.0, uw - 30.0, 9.5, PANGO_WEIGHT_MEDIUM, 0.94, 0.97, 1.0, 0.86);
    DrawPangoText(cr, weather_.location, 16.0, uh - 22.0, uw - 30.0, 8.0, PANGO_WEIGHT_NORMAL, 1.0, 1.0, 1.0, 0.62);
  }
  else
  {
    // Live System Telemetry tile (CPU & RAM bars)
    std::string header = "System Monitor";
    if (sys_.battery_pct >= 0)
    {
      char bbuf[32];
      std::snprintf(bbuf, sizeof(bbuf), "System • Bat %d%%", sys_.battery_pct);
      header = bbuf;
    }
    DrawPangoText(cr, header, 16.0, 10.0, uw - 30.0, 9.5, PANGO_WEIGHT_SEMIBOLD, 1.0, 1.0, 1.0, 0.95);

    char cbuf[32];
    std::snprintf(cbuf, sizeof(cbuf), "CPU  %d%%", sys_.cpu_pct);
    DrawPangoText(cr, cbuf, 16.0, 32.0, uw - 30.0, 8.5, PANGO_WEIGHT_NORMAL, 0.92, 0.98, 1.0, 0.84);

    double bar_x = 16.0;
    double bar_w = uw - 32.0;
    double bar_h = 5.0;
    cg.DrawRoundedRectangle(cr, 1.0f, bar_x, 49.0, 2.5, bar_w, bar_h, false);
    cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.16);
    cairo_fill(cr);
    double cpu_fill = std::max(4.0, bar_w * (sys_.cpu_pct / 100.0));
    cg.DrawRoundedRectangle(cr, 1.0f, bar_x, 49.0, 2.5, cpu_fill, bar_h, false);
    cairo_set_source_rgba(cr, 0.50, 0.95, 0.82, 0.92);
    cairo_fill(cr);

    std::string rstr = "RAM  " + sys_.mem_text;
    DrawPangoText(cr, rstr, 16.0, 62.0, uw - 30.0, 8.5, PANGO_WEIGHT_NORMAL, 0.92, 0.98, 1.0, 0.84);

    cg.DrawRoundedRectangle(cr, 1.0f, bar_x, 80.0, 2.5, bar_w, bar_h, false);
    cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.16);
    cairo_fill(cr);
    double mem_fill = std::max(4.0, bar_w * (sys_.mem_pct / 100.0));
    cg.DrawRoundedRectangle(cr, 1.0f, bar_x, 80.0, 2.5, mem_fill, bar_h, false);
    cairo_set_source_rgba(cr, 0.62, 0.84, 1.0, 0.92);
    cairo_fill(cr);
  }

  return texture_from_cairo_graphics(cg);
}

int MetroInfoHub::TileAtPoint(int x, int y) const
{
  int left = HUB_LEFT_PAD.CP(scale());
  int w = HUB_WIDTH.CP(scale());
  if (x < left || x > left + w)
    return -1;

  int top = HUB_HEADER_H.CP(scale()) + HUB_TILE_GAP.CP(scale());
  int th = HUB_TILE_H.CP(scale());
  int gap = HUB_TILE_GAP.CP(scale());

  for (int i = 0; i < NUM_TILES; ++i)
  {
    int ty = top + i * (th + gap);
    if (y >= ty && y <= ty + th)
      return i;
  }
  return -1;
}

void MetroInfoHub::OnMouseMove(int x, int y, int, int, unsigned long, unsigned long)
{
  int idx = TileAtPoint(x, y);
  if (idx != hovered_tile_)
  {
    hovered_tile_ = idx;
    QueueDraw();
  }
}

void MetroInfoHub::OnMouseLeave(int, int, unsigned long, unsigned long)
{
  if (hovered_tile_ != -1)
  {
    hovered_tile_ = -1;
    QueueDraw();
  }
}

void MetroInfoHub::LaunchCommand(std::string const& cmd)
{
  std::string target = cmd;
  if (gchar* found = g_find_program_in_path(cmd.c_str()))
  {
    target = found;
    g_free(found);
  }
  else
  {
    std::string prefix_bin = std::string(PREFIXPATH) + "/bin/" + cmd;
    if (g_file_test(prefix_bin.c_str(), G_FILE_TEST_IS_EXECUTABLE))
      target = prefix_bin;
  }
  g_spawn_command_line_async(target.c_str(), nullptr);
  ubus_.SendMessage(UBUS_OVERLAY_CLOSE_REQUEST);
}

void MetroInfoHub::OnMouseClick(int x, int y, unsigned long button_flags, unsigned long)
{
  if (nux::GetEventButton(button_flags) != nux::NUX_MOUSE_BUTTON1)
    return;

  int idx = TileAtPoint(x, y);
  if (idx == 0)
    LaunchCommand("unity-calendar");
  else if (idx == 1)
    LaunchCommand("unity-weather");
  else if (idx == 2)
    LaunchCommand("unity-task-manager");
}

void MetroInfoHub::Draw(nux::GraphicsEngine& graphics_engine, bool force_draw)
{
  if (textures_dirty_ || !header_tex_)
  {
    if (time_str_.empty())
      Refresh();
    RebuildTextures();
    textures_dirty_ = false;
  }

  nux::Geometry const& geo = GetGeometry();
  graphics_engine.PushClippingRectangle(geo);

  unsigned int alpha = 0, src = 0, dst = 0;
  graphics_engine.GetRenderStates().GetBlend(alpha, src, dst);
  graphics_engine.GetRenderStates().SetBlend(true, GL_ONE, GL_ONE_MINUS_SRC_ALPHA);

  nux::TexCoordXForm texxform;
  int left = geo.x + HUB_LEFT_PAD.CP(scale());
  int w = HUB_WIDTH.CP(scale());
  int hh = HUB_HEADER_H.CP(scale());
  int th = HUB_TILE_H.CP(scale());
  int gap = HUB_TILE_GAP.CP(scale());

  if (header_tex_)
  {
    graphics_engine.QRP_1Tex(left, geo.y, w, hh, header_tex_->GetDeviceTexture(), texxform, nux::color::White);
  }

  int y = geo.y + hh + gap;
  for (int i = 0; i < NUM_TILES; ++i)
  {
    auto const& tex = (hovered_tile_ == i) ? tile_hover_[i] : tile_normal_[i];
    if (tex)
    {
      graphics_engine.QRP_1Tex(left, y, w, th, tex->GetDeviceTexture(), texxform, nux::color::White);
    }
    y += th + gap;
  }

  graphics_engine.GetRenderStates().SetBlend(alpha, src, dst);
  graphics_engine.PopClippingRectangle();
}

void MetroInfoHub::DrawContent(nux::GraphicsEngine& graphics_engine, bool force_draw)
{
}

} // namespace dash
} // namespace unity
