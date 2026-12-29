// -*- Mode: C++; indent-tabs-mode: nil; tab-width: 2 -*-
/*
 * Copyright (C) 2026 Unity 7.8 Project
 *
 * This program is free software: you can redistribute it and/or modify it
 * under the terms of the GNU Lesser General Public License version 3, as
 * published by the Free Software Foundation.
 */

#include "ResultRendererMetroTile.h"

#include <algorithm>
#include <cmath>
#include <functional>
#include <sstream>

#include <pango/pangocairo.h>
#include <gtk/gtk.h>

#include "unity-shared/CairoTexture.h"
#include "unity-shared/RawPixel.h"
#include "unity-shared/TextureCache.h"
#include "unity-shared/ThemeSettings.h"
#include "unity-shared/UnitySettings.h"
#include "unity-shared/WindowManager.h"

namespace unity
{
namespace dash
{
namespace
{
const RawPixel METRO_TILE_WIDTH       = 216_em;
const RawPixel METRO_TILE_HEIGHT      = 104_em;
const RawPixel METRO_TILE_ICON_SIZE   =  44_em;
const RawPixel METRO_TILE_PADDING     =  14_em;
const RawPixel METRO_TILE_ICON_GAP    =  12_em;
const double   METRO_CORNER_RADIUS    =   6.0;

struct MetroTint
{
  double r, g, b;
};

// Harmonious muted MUA/Metro glass tints (never garish, legible over any blurred wallpaper)
const std::array<MetroTint, 6> METRO_TINTS = {{
  {0.16, 0.42, 0.68}, // Deep Cobalt
  {0.14, 0.48, 0.46}, // Slate Teal
  {0.34, 0.28, 0.58}, // Muted Indigo
  {0.54, 0.30, 0.20}, // Warm Terracotta
  {0.20, 0.46, 0.30}, // Forest Sage
  {0.44, 0.24, 0.42}, // Deep Plum
}};

void RenderTex(nux::GraphicsEngine& GfxContext,
               int x,
               int y,
               int width,
               int height,
               nux::ObjectPtr<nux::IOpenGLBaseTexture> const& texture,
               nux::TexCoordXForm& texxform,
               nux::Color const& color,
               float saturate)
{
  if (saturate == 1.0f)
  {
    GfxContext.QRP_1Tex(x, y, width, height, texture, texxform, color);
  }
  else
  {
    GfxContext.QRP_TexDesaturate(x, y, width, height, texture, texxform, color, saturate);
  }
}

std::string DeriveInfoSubtitle(Result const& row)
{
  std::string comment = row.comment();
  if (!comment.empty())
    return comment;

  std::string mime = row.mimetype();
  if (mime.find("image/") == 0)
    return "Image";
  if (mime.find("audio/") == 0)
    return "Audio";
  if (mime.find("video/") == 0)
    return "Video";
  if (mime.find("application/pdf") == 0)
    return "PDF Document";
  if (mime.find("text/") == 0)
    return "Document";
  if (mime == "inode/directory")
    return "Folder";

  std::string uri = row.uri();
  if (uri.find("application://") == 0)
    return "Application";
  if (uri.find("file://") == 0)
  {
    std::string path = uri.substr(7);
    auto slash = path.find_last_of('/');
    if (slash != std::string::npos && slash > 0)
    {
      auto prev = path.find_last_of('/', slash - 1);
      if (prev != std::string::npos)
      {
        std::string folder = path.substr(prev + 1, slash - prev - 1);
        if (!folder.empty())
          return folder;
      }
    }
    return "Local File";
  }

  return "Unity Item";
}

} // anonymous namespace

NUX_IMPLEMENT_OBJECT_TYPE(ResultRendererMetroTile);

ResultRendererMetroTile::ResultRendererMetroTile(NUX_FILE_LINE_DECL, bool neko_mode)
  : ResultRendererTile(NUX_FILE_LINE_PARAM, neko_mode)
  , textures_dirty_(true)
{
  width = METRO_TILE_WIDTH.CP(scale());
  height = METRO_TILE_HEIGHT.CP(scale());
  scale.changed.connect([this](double) {
    width = METRO_TILE_WIDTH.CP(scale());
    height = METRO_TILE_HEIGHT.CP(scale());
    textures_dirty_ = true;
  });
  WindowManager::Default().average_color.changed.connect([this](nux::Color const&) {
    textures_dirty_ = true;
  });
}

void ResultRendererMetroTile::EnsureTextures()
{
  if (!textures_dirty_ && normal_variants_[0])
    return;
  ReloadTextures();
  textures_dirty_ = false;
}

void ResultRendererMetroTile::ReloadTextures()
{
  width = METRO_TILE_WIDTH.CP(scale());
  height = METRO_TILE_HEIGHT.CP(scale());

  int w = std::max(1, width());
  int h = std::max(1, height());

  for (size_t i = 0; i < NUM_VARIANTS; ++i)
  {
    normal_variants_[i].Adopt(DrawTileSurface(i, false, w, h));
    highlight_variants_[i].Adopt(DrawTileSurface(i, true, w, h));
  }
}

size_t ResultRendererMetroTile::VariantForResult(Result const& row) const
{
  std::string key = !row.uri().empty() ? row.uri() : row.name();
  return std::hash<std::string>{}(key) % NUM_VARIANTS;
}

nux::BaseTexture* ResultRendererMetroTile::DrawTileSurface(size_t variant, bool highlighted, int w, int h)
{
  nux::CairoGraphics cg(CAIRO_FORMAT_ARGB32, w, h);
  cairo_surface_set_device_scale(cg.GetSurface(), scale(), scale());
  cairo_t* cr = cg.GetInternalContext();

  double uw = static_cast<double>(w) / scale();
  double uh = static_cast<double>(h) / scale();

  cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
  cairo_paint(cr);
  cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

  auto const& base_tint = METRO_TINTS[variant % NUM_VARIANTS];
  auto const& ch_col = WindowManager::Default().average_color();

  // Blend 72% harmonious Metro tint + 28% live Chameleon wallpaper color
  double r = base_tint.r * 0.72 + ch_col.red * 0.28;
  double g = base_tint.g * 0.72 + ch_col.green * 0.28;
  double b = base_tint.b * 0.72 + ch_col.blue * 0.28;

  if (highlighted)
  {
    r = std::min(1.0, r + 0.12);
    g = std::min(1.0, g + 0.12);
    b = std::min(1.0, b + 0.12);
  }

  // Diagonal frosted Metro glass fill
  cairo_pattern_t* grad = cairo_pattern_create_linear(0.0, 0.0, uw, uh);
  double a_top = highlighted ? 0.56 : 0.36;
  double a_bot = highlighted ? 0.44 : 0.26;
  cairo_pattern_add_color_stop_rgba(grad, 0.0, r * 1.15, g * 1.15, b * 1.15, a_top);
  cairo_pattern_add_color_stop_rgba(grad, 1.0, r * 0.65, g * 0.65, b * 0.65, a_bot);

  cg.DrawRoundedRectangle(cr, 1.0f, 0.5, 0.5, METRO_CORNER_RADIUS, uw - 1.0, uh - 1.0, false);
  cairo_set_source(cr, grad);
  cairo_fill_preserve(cr);
  cairo_pattern_destroy(grad);

  // Subtle top highlight sheen for glass depth
  cairo_save(cr);
  cairo_clip_preserve(cr);
  cairo_pattern_t* sheen = cairo_pattern_create_linear(0.0, 0.0, 0.0, uh * 0.45);
  cairo_pattern_add_color_stop_rgba(sheen, 0.0, 1.0, 1.0, 1.0, highlighted ? 0.16 : 0.09);
  cairo_pattern_add_color_stop_rgba(sheen, 1.0, 1.0, 1.0, 1.0, 0.0);
  cairo_set_source(cr, sheen);
  cairo_rectangle(cr, 0.0, 0.0, uw, uh * 0.45);
  cairo_fill(cr);
  cairo_pattern_destroy(sheen);

  // Crisp Metro left accent stripe
  double stripe_alpha = highlighted ? 0.95 : 0.55;
  double stripe_w = highlighted ? 3.5 : 2.5;
  cairo_set_source_rgba(cr, std::min(1.0, r + 0.35), std::min(1.0, g + 0.35), std::min(1.0, b + 0.35), stripe_alpha);
  cairo_rectangle(cr, 0.0, 0.0, stripe_w, uh);
  cairo_fill(cr);
  cairo_restore(cr);

  // Crisp 1px outer glass hairline border
  cairo_set_line_width(cr, highlighted ? 1.5 : 1.0);
  cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, highlighted ? 0.78 : 0.22);
  cairo_stroke(cr);

  return texture_from_cairo_graphics(cg);
}

void ResultRendererMetroTile::Render(nux::GraphicsEngine& GfxContext,
                                     Result& row,
                                     ResultRendererState state,
                                     nux::Geometry const& geometry,
                                     int x_offset, int y_offset,
                                     nux::Color const& color,
                                     float saturate)
{
  TextureContainer* container = row.renderer<TextureContainer*>();
  if (!container)
    return;

  EnsureTextures();

  nux::TexCoordXForm texxform;
  size_t variant = VariantForResult(row);
  bool highlighted = (state != ResultRendererState::RESULT_RENDERER_NORMAL);

  auto const& bg_tex = highlighted ? highlight_variants_[variant] : normal_variants_[variant];
  if (bg_tex)
  {
    RenderTex(GfxContext,
              geometry.x,
              geometry.y,
              geometry.width,
              geometry.height,
              bg_tex->GetDeviceTexture(),
              texxform,
              color,
              saturate);
  }

  int pad = METRO_TILE_PADDING.CP(scale());
  int icon_slot = METRO_TILE_ICON_SIZE.CP(scale());
  int icon_x = geometry.x + pad;
  int icon_y = geometry.y + (geometry.height - icon_slot) / 2;

  if (container->icon)
  {
    int iw = container->icon->GetWidth();
    int ih = container->icon->GetHeight();
    int draw_w = icon_slot;
    int draw_h = icon_slot;
    if (iw > 0 && ih > 0)
    {
      double ratio = std::min(static_cast<double>(icon_slot) / iw, static_cast<double>(icon_slot) / ih);
      draw_w = std::max(1, static_cast<int>(std::round(iw * ratio)));
      draw_h = std::max(1, static_cast<int>(std::round(ih * ratio)));
    }
    int cx = icon_x + (icon_slot - draw_w) / 2;
    int cy = icon_y + (icon_slot - draw_h) / 2;
    RenderTex(GfxContext,
              cx,
              cy,
              draw_w,
              draw_h,
              container->icon->GetDeviceTexture(),
              texxform,
              color,
              saturate);
  }

  if (container->text)
  {
    int text_x = icon_x + icon_slot + METRO_TILE_ICON_GAP.CP(scale());
    int text_y = geometry.y + (geometry.height - container->text->GetHeight()) / 2;
    RenderTex(GfxContext,
              text_x,
              text_y,
              container->text->GetWidth(),
              container->text->GetHeight(),
              container->text->GetDeviceTexture(),
              texxform,
              color,
              saturate);
  }
}

void ResultRendererMetroTile::LoadText(Result const& row)
{
  int text_w = METRO_TILE_WIDTH.CP(scale())
               - (METRO_TILE_PADDING.CP(scale()) * 2)
               - METRO_TILE_ICON_SIZE.CP(scale())
               - METRO_TILE_ICON_GAP.CP(scale());
  int text_h = METRO_TILE_HEIGHT.CP(scale()) - (METRO_TILE_PADDING.CP(scale()) * 2);
  text_w = std::max(16, text_w);
  text_h = std::max(16, text_h);

  double utext_w = static_cast<double>(text_w) / scale();
  double utext_h = static_cast<double>(text_h) / scale();

  nux::CairoGraphics cg(CAIRO_FORMAT_ARGB32, text_w, text_h);
  cairo_surface_set_device_scale(cg.GetSurface(), scale(), scale());
  cairo_t* cr = cg.GetInternalContext();

  cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
  cairo_paint(cr);
  cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

  GdkScreen* screen = gdk_screen_get_default();
  cairo_set_font_options(cr, gdk_screen_get_font_options(screen));

  std::string subtitle = DeriveInfoSubtitle(row);
  gchar* valid_name = g_utf8_make_valid(row.name().c_str(), -1);
  gchar* valid_sub = g_utf8_make_valid(subtitle.c_str(), -1);
  gchar* esc_name = g_markup_escape_text(valid_name ? valid_name : "", -1);
  gchar* esc_sub = g_markup_escape_text(valid_sub ? valid_sub : "", -1);
  g_free(valid_name);
  g_free(valid_sub);

  // Title layout (up to 2 crisp lines)
  PangoLayout* title_layout = pango_cairo_create_layout(cr);
  PangoFontDescription* title_desc = pango_font_description_from_string(theme::Settings::Get()->font().c_str());
  pango_font_description_set_weight(title_desc, PANGO_WEIGHT_SEMIBOLD);
  pango_font_description_set_size(title_desc, 10.5 * PANGO_SCALE);
  pango_layout_set_font_description(title_layout, title_desc);
  pango_layout_set_alignment(title_layout, PANGO_ALIGN_LEFT);
  pango_layout_set_wrap(title_layout, PANGO_WRAP_WORD_CHAR);
  pango_layout_set_ellipsize(title_layout, PANGO_ELLIPSIZE_END);
  pango_layout_set_width(title_layout, static_cast<int>(utext_w * PANGO_SCALE));
  pango_layout_set_height(title_layout, -2);
  pango_layout_set_markup(title_layout, esc_name, -1);

  PangoContext* pctx = pango_layout_get_context(title_layout);
  pango_cairo_context_set_font_options(pctx, gdk_screen_get_font_options(screen));
  pango_cairo_context_set_resolution(pctx, 96.0 * Settings::Instance().font_scaling());
  pango_layout_context_changed(title_layout);

  PangoRectangle title_rect = {0, 0, 0, 0};
  pango_layout_get_pixel_extents(title_layout, nullptr, &title_rect);

  // Subtitle / Info layout (up to 2 muted lines)
  PangoLayout* sub_layout = pango_cairo_create_layout(cr);
  PangoFontDescription* sub_desc = pango_font_description_from_string(theme::Settings::Get()->font().c_str());
  pango_font_description_set_weight(sub_desc, PANGO_WEIGHT_NORMAL);
  pango_font_description_set_size(sub_desc, 8.5 * PANGO_SCALE);
  pango_layout_set_font_description(sub_layout, sub_desc);
  pango_layout_set_alignment(sub_layout, PANGO_ALIGN_LEFT);
  pango_layout_set_wrap(sub_layout, PANGO_WRAP_WORD_CHAR);
  pango_layout_set_ellipsize(sub_layout, PANGO_ELLIPSIZE_END);
  pango_layout_set_width(sub_layout, static_cast<int>(utext_w * PANGO_SCALE));
  pango_layout_set_height(sub_layout, -2);
  pango_layout_set_markup(sub_layout, esc_sub, -1);

  PangoContext* sctx = pango_layout_get_context(sub_layout);
  pango_cairo_context_set_font_options(sctx, gdk_screen_get_font_options(screen));
  pango_cairo_context_set_resolution(sctx, 96.0 * Settings::Instance().font_scaling());
  pango_layout_context_changed(sub_layout);

  PangoRectangle sub_rect = {0, 0, 0, 0};
  pango_layout_get_pixel_extents(sub_layout, nullptr, &sub_rect);

  double gap = 3.0;
  double total_h = title_rect.height + gap + sub_rect.height;
  double start_y = std::max(0.0, (utext_h - total_h) * 0.5);

  cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.98);
  cairo_move_to(cr, 0.0, start_y);
  pango_cairo_show_layout(cr, title_layout);

  cairo_set_source_rgba(cr, 0.92, 0.95, 1.0, 0.72);
  cairo_move_to(cr, 0.0, start_y + title_rect.height + gap);
  pango_cairo_show_layout(cr, sub_layout);

  g_free(esc_name);
  g_free(esc_sub);
  pango_font_description_free(title_desc);
  pango_font_description_free(sub_desc);
  g_object_unref(title_layout);
  g_object_unref(sub_layout);

  TextureContainer* container = row.renderer<TextureContainer*>();
  if (container)
    container->text = texture_ptr_from_cairo_graphics(cg);
}

} // namespace dash
} // namespace unity
