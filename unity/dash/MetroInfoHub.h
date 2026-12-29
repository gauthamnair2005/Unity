// -*- Mode: C++; indent-tabs-mode: nil; tab-width: 2 -*-
/*
 * Copyright (C) 2026 Unity 7.8 Project
 *
 * This program is free software: you can redistribute it and/or modify it
 * under the terms of the GNU General Public License version 3 as
 * published by the Free Software Foundation.
 */

#ifndef UNITYSHELL_METRO_INFO_HUB_H
#define UNITYSHELL_METRO_INFO_HUB_H

#include <array>
#include <string>

#include <Nux/Nux.h>
#include <Nux/View.h>
#include "unity-shared/UBusWrapper.h"

namespace unity
{
namespace dash
{

class MetroInfoHub : public nux::View
{
  NUX_DECLARE_OBJECT_TYPE(MetroInfoHub, nux::View);

public:
  MetroInfoHub(NUX_FILE_LINE_PROTO);
  virtual ~MetroInfoHub() {}

  nux::Property<double> scale;

  void Refresh();

protected:
  virtual void Draw(nux::GraphicsEngine& graphics_engine, bool force_draw);
  virtual void DrawContent(nux::GraphicsEngine& graphics_engine, bool force_draw);
  virtual bool AcceptKeyNavFocus() { return false; }

private:
  static constexpr int NUM_TILES = 3;

  struct WeatherInfo
  {
    std::string temp;
    std::string condition;
    std::string location;
  };

  struct SystemInfo
  {
    int cpu_pct;
    int mem_pct;
    std::string mem_text;
    int battery_pct;
  };

  void UpdateSize();
  void RebuildTextures();
  nux::BaseTexture* RenderHeaderTexture(int w, int h);
  nux::BaseTexture* RenderTileTexture(int tile_index, bool hovered, int w, int h);

  WeatherInfo ReadWeatherInfo() const;
  SystemInfo ReadSystemInfo();

  int TileAtPoint(int x, int y) const;
  void OnMouseMove(int x, int y, int dx, int dy, unsigned long button_flags, unsigned long key_flags);
  void OnMouseLeave(int x, int y, unsigned long button_flags, unsigned long key_flags);
  void OnMouseClick(int x, int y, unsigned long button_flags, unsigned long key_flags);
  void LaunchCommand(std::string const& cmd);

  int hovered_tile_;
  bool textures_dirty_;
  unsigned long long prev_cpu_total_;
  unsigned long long prev_cpu_idle_;

  WeatherInfo weather_;
  SystemInfo sys_;
  std::string time_str_;
  std::string date_str_;

  nux::ObjectPtr<nux::BaseTexture> header_tex_;
  std::array<nux::ObjectPtr<nux::BaseTexture>, NUM_TILES> tile_normal_;
  std::array<nux::ObjectPtr<nux::BaseTexture>, NUM_TILES> tile_hover_;

  UBusManager ubus_;
};

} // namespace dash
} // namespace unity

#endif // UNITYSHELL_METRO_INFO_HUB_H
