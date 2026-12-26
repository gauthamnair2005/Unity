// -*- Mode: C++; indent-tabs-mode: nil; tab-width: 2 -*-
/*
 * Copyright (C) 2026 Unity 7.8 Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License version 3 as
 * published by the Free Software Foundation.
 */

#ifndef UNITY_HOST_LOGO_RESOLVER_H
#define UNITY_HOST_LOGO_RESOLVER_H

#include <fstream>
#include <string>
#include <vector>
#include <glib.h>
#include <gtk/gtk.h>
#include "unity-shared/ThemeSettings.h"

namespace unity
{
namespace launcher
{

inline std::string ReadOsReleaseLogo()
{
  const char* paths[] = { "/etc/os-release", "/usr/lib/os-release" };
  for (const char* p : paths)
  {
    std::ifstream f(p);
    if (!f.is_open())
      continue;
    std::string line;
    while (std::getline(f, line))
    {
      if (line.compare(0, 5, "LOGO=") == 0)
      {
        std::string val = line.substr(5);
        while (!val.empty() && (val.front() == '"' || val.front() == '\'' || val.front() == ' '))
          val.erase(val.begin());
        while (!val.empty() && (val.back() == '"' || val.back() == '\'' || val.back() == ' ' || val.back() == '\r'))
          val.pop_back();
        if (!val.empty())
          return val;
      }
    }
  }
  return {};
}

inline std::string ResolveHostOsLogo(const std::string& pkgdatadir)
{
  std::vector<std::string> candidates;
  std::string os_logo = ReadOsReleaseLogo();
  if (!os_logo.empty())
  {
    candidates.push_back(os_logo);
    if (os_logo.find("-icon") == std::string::npos)
      candidates.push_back(os_logo + "-icon");
  }
  candidates.push_back("distributor-logo");
  candidates.push_back("start-here");

  // 1. Resolve via active GTK icon theme first (returns exact SVG/PNG path or theme icon name)
  if (GtkIconTheme* theme = gtk_icon_theme_get_default())
  {
    for (const auto& name : candidates)
    {
      if (gtk_icon_theme_has_icon(theme, name.c_str()))
        return name;
    }
  }

  // 2. Check /usr/share/pixmaps for distro-provided logo files
  for (const auto& name : candidates)
  {
    const std::string svg_path = "/usr/share/pixmaps/" + name + ".svg";
    if (g_file_test(svg_path.c_str(), G_FILE_TEST_EXISTS))
      return svg_path;
    const std::string png_path = "/usr/share/pixmaps/" + name + ".png";
    if (g_file_test(png_path.c_str(), G_FILE_TEST_EXISTS))
      return png_path;
  }

  // 3. Final fallback to theme's launcher_bfb asset (never hardcoded to a single distro)
  return theme::Settings::Get()->ThemedFilePath("launcher_bfb", {pkgdatadir});
}

} // namespace launcher
} // namespace unity

#endif // UNITY_HOST_LOGO_RESOLVER_H
