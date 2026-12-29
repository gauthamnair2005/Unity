// -*- Mode: C++; indent-tabs-mode: nil; tab-width: 2 -*-
/*
 * Copyright (C) 2026 Unity 7.8 Project
 *
 * This program is free software: you can redistribute it and/or modify it
 * under the terms of the GNU Lesser General Public License version 3, as
 * published by the Free Software Foundation.
 */

#ifndef UNITYSHELL_RESULT_RENDERER_METRO_TILE_H
#define UNITYSHELL_RESULT_RENDERER_METRO_TILE_H

#include <array>
#include "ResultRendererTile.h"

namespace unity
{
namespace dash
{

class ResultRendererMetroTile : public ResultRendererTile
{
public:
  NUX_DECLARE_OBJECT_TYPE(ResultRendererMetroTile, ResultRendererTile);

  ResultRendererMetroTile(NUX_FILE_LINE_PROTO, bool neko_mode = false);
  virtual ~ResultRendererMetroTile() {}

  virtual void Render(nux::GraphicsEngine& GfxContext,
                      Result& row,
                      ResultRendererState state,
                      nux::Geometry const& geometry,
                      int x_offset, int y_offset,
                      nux::Color const& color,
                      float saturate);

protected:
  virtual void LoadText(Result const& row);

private:
  static constexpr size_t NUM_VARIANTS = 6;

  void ReloadTextures();
  void EnsureTextures();
  size_t VariantForResult(Result const& row) const;
  nux::BaseTexture* DrawTileSurface(size_t variant, bool highlighted, int width, int height);

  bool textures_dirty_;
  std::array<nux::ObjectPtr<nux::BaseTexture>, NUM_VARIANTS> normal_variants_;
  std::array<nux::ObjectPtr<nux::BaseTexture>, NUM_VARIANTS> highlight_variants_;
};

} // namespace dash
} // namespace unity

#endif // UNITYSHELL_RESULT_RENDERER_METRO_TILE_H
