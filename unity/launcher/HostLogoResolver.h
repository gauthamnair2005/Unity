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

#include <algorithm>
#include <cctype>
#include <fstream>
#include <map>
#include <string>
#include <vector>
#include <glib.h>
#include <gtk/gtk.h>
#include "unity-shared/ThemeSettings.h"

namespace unity
{
namespace launcher
{

inline std::string TrimLogoVal(std::string val)
{
  while (!val.empty() && (val.front() == '"' || val.front() == '\'' || val.front() == ' ' || val.front() == '\t'))
    val.erase(val.begin());
  while (!val.empty() && (val.back() == '"' || val.back() == '\'' || val.back() == ' ' || val.back() == '\t' || val.back() == '\r' || val.back() == '\n'))
    val.pop_back();
  return val;
}

inline std::map<std::string, std::string> ReadOsReleaseMap()
{
  std::map<std::string, std::string> kv;
  const char* paths[] = { "/etc/os-release", "/usr/lib/os-release" };
  for (const char* p : paths)
  {
    std::ifstream f(p);
    if (!f.is_open())
      continue;
    std::string line;
    while (std::getline(f, line))
    {
      auto eq = line.find('=');
      if (eq == std::string::npos || eq == 0)
        continue;
      std::string k = line.substr(0, eq);
      std::string v = TrimLogoVal(line.substr(eq + 1));
      if (!v.empty() && kv.find(k) == kv.end())
        kv[k] = v;
    }
    if (!kv.empty())
      break;
  }
  return kv;
}

inline std::string ResolvePlymouthFlavorLogo()
{
  const char* plymouth_cfgs[] = {
    "/etc/alternatives/default.plymouth",
    "/usr/share/plymouth/themes/default.plymouth"
  };
  for (const char* cfg : plymouth_cfgs)
  {
    std::ifstream f(cfg);
    if (!f.is_open())
      continue;
    std::string line, image_dir, theme_name;
    while (std::getline(f, line))
    {
      if (line.compare(0, 9, "ImageDir=") == 0)
        image_dir = TrimLogoVal(line.substr(9));
      else if (line.compare(0, 5, "Name=") == 0)
        theme_name = TrimLogoVal(line.substr(5));
    }
    if (image_dir.empty())
      continue;

    // Skip generic non-flavor themes (spinner/bgrt/details/ubuntu-text) so we
    // don't accidentally grab a generic spinner frame instead of a flavor emblem.
    std::string low = image_dir;
    std::transform(low.begin(), low.end(), low.begin(), [](unsigned char c) { return std::tolower(c); });
    const bool is_generic =
        (low.rfind("/bgrt") == low.size() - 5) ||
        (low.rfind("/spinner") == low.size() - 8) ||
        (low.rfind("/details") == low.size() - 8) ||
        (low.rfind("/ubuntu-text") == low.size() - 12);
    if (is_generic)
      continue;

    std::string base = image_dir;
    auto slash = base.rfind('/');
    if (slash != std::string::npos)
      base = base.substr(slash + 1);

    const std::vector<std::string> candidates = {
      image_dir + "/bgrt-fallback.png",
      image_dir + "/bgrt-fallback.svg",
      image_dir + "/" + base + "-logo.png",
      image_dir + "/" + base + "-logo.svg",
      image_dir + "/logo.png",
      image_dir + "/logo.svg",
      image_dir + "/" + base + ".png",
      image_dir + "/" + base + ".svg"
    };
    for (const auto& c : candidates)
    {
      if (g_file_test(c.c_str(), G_FILE_TEST_IS_REGULAR))
        return c;
    }
  }
  return {};
}

inline std::string ResolveUbuntuFlavorLogo()
{
  // 1. Active Plymouth flavor theme (authoritative for official Ubuntu flavors:
  //    Ubuntu Unity, Kubuntu, Xubuntu, Lubuntu, Ubuntu MATE, Budgie, Cinnamon, Studio, Edubuntu, Kylin)
  std::string ply = ResolvePlymouthFlavorLogo();
  if (!ply.empty())
    return ply;

  // 2. Installed Ubuntu flavor real logo assets (never generated)
  static const char* flavor_assets[] = {
    // Ubuntu Unity
    "/usr/share/plymouth/themes/ubuntu-unity/bgrt-fallback.png",
    "/usr/share/unity/icons/launcher_bfb.svg",
    // Kubuntu
    "/usr/share/pixmaps/kubuntu-logo.svg",
    "/usr/share/pixmaps/kubuntu-logo.png",
    "/usr/share/plymouth/themes/kubuntu-logo/kubuntu-logo.png",
    "/usr/share/plymouth/themes/kubuntu-logo/bgrt-fallback.png",
    // Xubuntu
    "/usr/share/pixmaps/xubuntu-logo.svg",
    "/usr/share/pixmaps/xubuntu-logo.png",
    "/usr/share/plymouth/themes/xubuntu-logo/logo.png",
    "/usr/share/plymouth/themes/xubuntu-logo/bgrt-fallback.png",
    // Lubuntu
    "/usr/share/pixmaps/lubuntu-logo.svg",
    "/usr/share/pixmaps/lubuntu-logo.png",
    "/usr/share/plymouth/themes/lubuntu-logo/lubuntu-logo.png",
    "/usr/share/plymouth/themes/lubuntu-logo/bgrt-fallback.png",
    // Ubuntu MATE
    "/usr/share/pixmaps/ubuntu-mate-logo.svg",
    "/usr/share/pixmaps/ubuntu-mate-logo.png",
    "/usr/share/plymouth/themes/ubuntu-mate-logo/ubuntu-mate-logo.png",
    "/usr/share/plymouth/themes/ubuntu-mate-logo/bgrt-fallback.png",
    // Ubuntu Budgie
    "/usr/share/pixmaps/ubuntu-budgie-logo.svg",
    "/usr/share/pixmaps/ubuntu-budgie-logo.png",
    "/usr/share/plymouth/themes/ubuntu-budgie-logo/ubuntu-budgie-logo.png",
    // Ubuntu Cinnamon
    "/usr/share/pixmaps/ubuntucinnamon-logo.svg",
    "/usr/share/plymouth/themes/ubuntucinnamon-spinner/bgrt-fallback.png",
    // Ubuntu Studio
    "/usr/share/pixmaps/ubuntustudio-logo.svg",
    "/usr/share/plymouth/themes/ubuntustudio-logo/logo.png",
    // Edubuntu / Ubuntu Kylin
    "/usr/share/pixmaps/edubuntu-logo.svg",
    "/usr/share/plymouth/themes/edubuntu-logo/logo.png",
    "/usr/share/pixmaps/ubuntukylin-logo.svg",
    "/usr/share/plymouth/themes/ubuntukylin-logo/logo.png",
  };
  for (const char* path : flavor_assets)
  {
    if (g_file_test(path, G_FILE_TEST_IS_REGULAR))
      return path;
  }
  return {};
}

inline std::string FindRealOsIconFile(const std::string& name)
{
  if (name.empty())
    return {};
  const std::vector<std::string> dirs = {
    "/usr/share/pixmaps",
    "/usr/share/icons/hicolor/scalable/apps",
    "/usr/share/icons/hicolor/scalable/places",
    "/usr/share/icons/hicolor/256x256/apps",
    "/usr/share/icons/hicolor/256x256/places",
    "/usr/share/icons/hicolor/128x128/apps",
    "/usr/share/icons/hicolor/128x128/places",
    "/usr/share/icons/hicolor/64x64/apps",
    "/usr/share/icons/hicolor/48x48/apps",
    "/usr/share/icons/Yaru/256x256/places",
    "/usr/share/icons/Yaru/scalable/places",
  };
  for (const auto& d : dirs)
  {
    for (const char* ext : { ".svg", ".png" })
    {
      std::string p = d + "/" + name + ext;
      if (g_file_test(p.c_str(), G_FILE_TEST_IS_REGULAR))
        return p;
    }
  }
  return {};
}

inline std::string ResolveHostOsLogo(const std::string& pkgdatadir)
{
  auto osr = ReadOsReleaseMap();
  std::string id = osr["ID"];
  std::string id_like = osr["ID_LIKE"];
  std::string os_logo = osr["LOGO"];
  std::transform(id.begin(), id.end(), id.begin(), [](unsigned char c) { return std::tolower(c); });
  std::transform(id_like.begin(), id_like.end(), id_like.begin(), [](unsigned char c) { return std::tolower(c); });

  // 1. Flavor-aware Ubuntu detection: always prefer the installed Ubuntu flavor's
  //    real OS emblem (e.g. Ubuntu Unity, Kubuntu, Xubuntu, Lubuntu, MATE, Budgie, Cinnamon)
  //    over base Ubuntu's generic logo.
  if (id == "ubuntu" || id_like.find("ubuntu") != std::string::npos)
  {
    // Optional Ubuntu-only tweak: Classic Canonical Unity Ubuntu BFB logo
    if (const char* cfg_dir = g_get_user_config_dir())
    {
      std::string flag = std::string(cfg_dir) + "/unity-7.8/classic-ubuntu-bfb";
      if (g_file_test(flag.c_str(), G_FILE_TEST_EXISTS))
      {
        const std::vector<std::string> classic_paths = {
          pkgdatadir + "/launcher_bfb.png",
          "/opt/unity-7.8/share/unity/icons/launcher_bfb.png",
          "/usr/share/unity/icons/launcher_bfb.png",
        };
        for (const auto& cp : classic_paths)
        {
          if (g_file_test(cp.c_str(), G_FILE_TEST_IS_REGULAR))
            return cp;
        }
      }
    }

    std::string flavor_logo = ResolveUbuntuFlavorLogo();
    if (!flavor_logo.empty())
      return flavor_logo;
  }

  // 2. Real distro-installed logo from /etc/os-release LOGO= (never generated)
  std::vector<std::string> candidates;
  if (!os_logo.empty())
  {
    candidates.push_back(os_logo);
    if (os_logo.find("-icon") == std::string::npos)
      candidates.push_back(os_logo + "-icon");
  }
  if (!id.empty())
  {
    candidates.push_back("distributor-logo-" + id);
    candidates.push_back(id + "-logo");
  }
  candidates.push_back("distributor-logo");

  for (const auto& name : candidates)
  {
    std::string real_file = FindRealOsIconFile(name);
    if (!real_file.empty())
      return real_file;
  }

  // 3. Active Plymouth real OS emblem for non-Ubuntu distros
  std::string ply = ResolvePlymouthFlavorLogo();
  if (!ply.empty())
    return ply;

  // 4. Active GTK icon theme lookup for distro emblem
  if (GtkIconTheme* theme = gtk_icon_theme_get_default())
  {
    for (const auto& name : candidates)
    {
      if (gtk_icon_theme_has_icon(theme, name.c_str()))
        return name;
    }
  }

  // 5. Final fallback to host OS / theme launcher_bfb asset
  if (g_file_test("/usr/share/unity/icons/launcher_bfb.svg", G_FILE_TEST_IS_REGULAR))
    return "/usr/share/unity/icons/launcher_bfb.svg";
  if (g_file_test("/usr/share/unity/icons/launcher_bfb.png", G_FILE_TEST_IS_REGULAR))
    return "/usr/share/unity/icons/launcher_bfb.png";
  return theme::Settings::Get()->ThemedFilePath("launcher_bfb", {pkgdatadir});
}

} // namespace launcher
} // namespace unity

#endif // UNITY_HOST_LOGO_RESOLVER_H
