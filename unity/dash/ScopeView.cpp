// -*- Mode: C++; indent-tabs-mode: nil; tab-width: 2 -*-
/*
 * Copyright (C) 2010-2014 Canonical Ltd
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License version 3 as
 * published by the Free Software Foundation.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 *
 * Authored by: Neil Jagdish Patel <neil.patel@canonical.com>
 */

#include "ScopeView.h"

#include <NuxCore/Logger.h>
#include <Nux/HScrollBar.h>
#include <Nux/VScrollBar.h>

#include "unity-shared/DashStyle.h"

#include "ResultRendererTile.h"
#include "ResultRendererHorizontalTile.h"
#include "ResultRendererMetroTile.h"
#include "unity-shared/CairoTexture.h"
#include "unity-shared/UBusMessages.h"
#include "unity-shared/UBusWrapper.h"
#include "unity-shared/OverlayScrollView.h"
#include "unity-shared/GraphicsUtils.h"
#include "unity-shared/UnitySettings.h"

#include "config.h"
#include <glib/gi18n-lib.h>

namespace unity
{
namespace dash
{
DECLARE_LOGGER(logger, "unity.dash.scopeview");
DECLARE_LOGGER(focus_logger, "unity.dash.scopeview.focus");

namespace
{
const RawPixel CARD_VIEW_GAP_VERT  = 24_em; // pixels
const RawPixel CARD_VIEW_GAP_HORIZ = 25_em; // pixels
const RawPixel METRO_TILE_GAP_HORIZ = 12_em;
const RawPixel METRO_TILE_GAP_VERT  = 12_em;
const RawPixel METRO_GROUP_GAP      = 28_em;
const RawPixel METRO_HBAR_HEIGHT    = 10_em;
const RawPixel FOCUSED_OFFSET      = 30_em;
const double DEFAULT_SCALE         = 1.0;
}

// Sleek translucent horizontal overlay scrollbar for Metro Dash mode
class MetroHScrollBar : public nux::HScrollBar
{
public:
  MetroHScrollBar(NUX_FILE_LINE_DECL)
    : nux::HScrollBar(NUX_FILE_LINE_PARAM)
    , scale(1.0)
  {
    int h = METRO_HBAR_HEIGHT.CP(scale());
    SetMinimumHeight(h);
    SetMaximumHeight(h);
    _scroll_left_button->SetMinimumWidth(0);
    _scroll_left_button->SetMaximumWidth(0);
    _scroll_right_button->SetMinimumWidth(0);
    _scroll_right_button->SetMaximumWidth(0);
    _track->SetMinimumHeight(h);
    _track->SetMaximumHeight(h);
    _slider->SetMinimumHeight(h);
    _slider->SetMaximumHeight(h);

    scale.changed.connect([this](double s) {
      int nh = METRO_HBAR_HEIGHT.CP(s);
      SetMinimumHeight(nh);
      SetMaximumHeight(nh);
      _track->SetMinimumHeight(nh);
      _track->SetMaximumHeight(nh);
      _slider->SetMinimumHeight(nh);
      _slider->SetMaximumHeight(nh);
      slider_tex_.Release();
      QueueDraw();
    });
  }

  nux::Property<double> scale;

  virtual void Draw(nux::GraphicsEngine& graphics_engine, bool force_draw)
  {
    if (content_width_ <= container_width_)
      return;

    nux::Geometry const& base = GetGeometry();
    nux::Geometry const& slider_geo = _slider->GetGeometry();
    if (base.width <= 0 || base.height <= 0 || slider_geo.width <= 0)
      return;

    graphics_engine.PushClippingRectangle(base);
    unsigned int alpha = 0, src = 0, dst = 0;
    graphics_engine.GetRenderStates().GetBlend(alpha, src, dst);
    graphics_engine.GetRenderStates().SetBlend(true, GL_ONE, GL_ONE_MINUS_SRC_ALPHA);

    int pill_h = std::max(4, static_cast<int>(5 * scale()));
    int pill_y = base.y + (base.height - pill_h) / 2;

    // Subtle frosted track
    graphics_engine.QRP_Color(base.x + 8, pill_y + 1, std::max(0, base.width - 16), std::max(2, pill_h - 2),
                              nux::Color(0.10f, 0.10f, 0.10f, 0.10f));

    // Rounded translucent pill thumb
    int sw = std::max(24, slider_geo.width);
    if (!slider_tex_ || slider_tex_->GetWidth() != sw || slider_tex_->GetHeight() != pill_h)
    {
      nux::CairoGraphics cg(CAIRO_FORMAT_ARGB32, sw, pill_h);
      cairo_t* cr = cg.GetInternalContext();
      cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
      cairo_paint(cr);
      cairo_set_operator(cr, CAIRO_OPERATOR_OVER);
      cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.52);
      cg.DrawRoundedRectangle(cr, 1.0f, 0.0, 0.0, pill_h * 0.5, sw, pill_h, false);
      cairo_fill(cr);
      slider_tex_ = texture_ptr_from_cairo_graphics(cg);
    }

    if (slider_tex_)
    {
      nux::TexCoordXForm texxform;
      graphics_engine.QRP_1Tex(slider_geo.x, pill_y, sw, pill_h,
                               slider_tex_->GetDeviceTexture(), texxform, nux::color::White);
    }

    graphics_engine.GetRenderStates().SetBlend(alpha, src, dst);
    graphics_engine.PopClippingRectangle();
  }

private:
  nux::ObjectPtr<nux::BaseTexture> slider_tex_;
};

// This is so we can access some protected members in scrollview.
class ScopeScrollView: public dash::ScrollView
{
public:
  ScopeScrollView(NUX_FILE_LINE_DECL)
    : ScrollView(NUX_FILE_LINE_PARAM)
    , right_area_(nullptr)
    , up_area_(nullptr)
    , horizontal_mode_(false)
    , metro_hbar_(nullptr)
  {
    // Swap default Nux HScrollBar with our translucent MetroHScrollBar
    if (_hscrollbar)
    {
      _hscrollbar->UnParentObject();
      _hscrollbar->UnReference();
      _hscrollbar = nullptr;
    }
    metro_hbar_ = new MetroHScrollBar(NUX_TRACKER_LOCATION);
    metro_hbar_->Reference();
    metro_hbar_->SetParentObject(this);
    metro_hbar_->OnScrollLeft.connect(sigc::mem_fun(this, &nux::ScrollView::ScrollLeft));
    metro_hbar_->OnScrollRight.connect(sigc::mem_fun(this, &nux::ScrollView::ScrollRight));
    _hscrollbar = metro_hbar_;

    scale.changed.connect([this](double s) {
      if (metro_hbar_)
        metro_hbar_->scale = s;
    });

    // Convert vertical wheel ticks to smooth horizontal scrolling in Metro mode
    mouse_wheel.clear();
    mouse_wheel.connect([this](int x, int y, int wheel_delta, unsigned long button_flags, unsigned long key_flags) {
      if (horizontal_mode_)
      {
        int step = std::max(64, m_MouseWheelScrollSize * 3);
        if (wheel_delta > 0)
          ScrollLeft(1.0f, step);
        else if (wheel_delta < 0)
          ScrollRight(1.0f, step);
        QueueDraw();
      }
      else
      {
        RecvMouseWheel(x, y, wheel_delta, static_cast<long>(button_flags), key_flags);
      }
    });

    OnVisibleChanged.connect([this] (nux::Area* /*area*/, bool visible) {
      if (m_horizontal_scrollbar_enable)
        _hscrollbar->SetVisible(visible);
      if (m_vertical_scrollbar_enable)
        _vscrollbar->SetVisible(visible);
    });
  }

  void SetHorizontalMode(bool horizontal)
  {
    horizontal_mode_ = horizontal;
    EnableVerticalScrollBar(!horizontal);
    EnableHorizontalScrollBar(horizontal);
    ResetScrollToUp();
    ResetScrollToLeft();
  }

  bool IsHorizontalMode() const
  {
    return horizontal_mode_;
  }

  void PerformHorizontalPage(ScrollDir dir)
  {
    int page = std::max(240, static_cast<int>(GetGeometry().width * 0.75));
    if (dir == ScrollDir::UP)
      ScrollLeft(1.0f, page);
    else
      ScrollRight(1.0f, page);
    QueueDraw();
  }

  void ScrollToPosition(nux::Geometry const& position)
  {
    nux::Geometry const& geo = GetGeometry();

    if (horizontal_mode_)
    {
      int child_x = position.x - geo.x;
      int child_x_diff = child_x - abs(_delta_x);

      if (child_x_diff + position.width < geo.width && child_x_diff >= 0)
        return;

      if (child_x_diff < 0)
        ScrollLeft(1, abs(child_x_diff));
      else
        ScrollRight(1, (child_x_diff - geo.width) + position.width);
      return;
    }

    // much of this code is copied from Nux/ScrollView.cpp
    int child_y = position.y - geo.y;
    int child_y_diff = child_y - abs (_delta_y);

    if (child_y_diff + position.height < geo.height && child_y_diff >= 0)
    {
      return;
    }

    if (child_y_diff < 0)
    {
      ScrollUp (1, abs (child_y_diff));
    }
    else
    {
      int size = child_y_diff - geo.height;

      // always keeps the top of a view on the screen
      size += position.height;

      ScrollDown (1, size);
    }
  }

  void SetRightArea(nux::Area* area)
  {
    right_area_ = area;
  }

  void SetUpArea(nux::Area* area)
  {
    up_area_ = area;
  }

  void EnableScrolling(bool enable_scrolling)
  {
    _vscrollbar->SetInputEventSensitivity(enable_scrolling);
    if (_hscrollbar)
      _hscrollbar->SetInputEventSensitivity(enable_scrolling);
  }

  nux::VScrollBar* GetScrollbar() const
  {
    return _vscrollbar;
  }

  nux::HScrollBar* GetHScrollbar() const
  {
    return _hscrollbar;
  }

protected:

  // This is so we can break the natural key navigation path.
  nux::Area* KeyNavIteration(nux::KeyNavDirection direction)
  {
    nux::Area* focus_area = nux::GetWindowCompositor().GetKeyFocusArea();

    if (!horizontal_mode_ && direction == nux::KEY_NAV_RIGHT && focus_area && focus_area->IsChildOf(this))
      return right_area_;
    else if (direction == nux::KEY_NAV_UP && focus_area && focus_area->IsChildOf(this))
      return up_area_;
    else
      return nux::ScrollView::KeyNavIteration(direction);
  }

private:
  nux::Area* right_area_;
  nux::Area* up_area_;
  bool horizontal_mode_;
  MetroHScrollBar* metro_hbar_;
};


NUX_IMPLEMENT_OBJECT_TYPE(ScopeView);

ScopeView::ScopeView(Scope::Ptr const& scope, nux::Area* show_filters)
: nux::View(NUX_TRACKER_LOCATION)
, filters_expanded(false)
, can_refine_search(false)
, scale(DEFAULT_SCALE)
, neko_mode(false)
, scope_(scope)
, no_results_active_(false)
, last_good_filter_model_(-1)
, filter_expansion_pushed_(false)
, scope_connected_(scope ? scope->connected : false)
, search_on_next_connect_(false)
, current_focus_category_position_(-1)
, metro_info_hub_(nullptr)
, metro_mode_(Settings::Instance().dash_layout_mode() == DashLayoutMode::METRO)
{
  SetupViews(show_filters);

  search_string.SetGetterFunction([this] { return search_string_; });
  filters_expanded.changed.connect(sigc::mem_fun(this, &ScopeView::OnScopeFilterExpanded));
  view_type.changed.connect(sigc::mem_fun(this, &ScopeView::OnViewTypeChanged));
  scale.changed.connect(sigc::mem_fun(this, &ScopeView::UpdateScale));

  conn_manager_.Add(Settings::Instance().dash_layout_mode.changed.connect([this](DashLayoutMode mode) {
    ApplyLayoutMode(mode == DashLayoutMode::METRO);
  }));
  conn_manager_.Add(Settings::Instance().dash_metro_info_tiles.changed.connect([this](bool) {
    UpdateMetroHubVisibility();
  }));
  conn_manager_.Add(Settings::Instance().form_factor.changed.connect([this](FormFactor) {
    UpdateMetroRows();
  }));

  auto conn = nux::GetWindowCompositor().key_nav_focus_change.connect(sigc::mem_fun(this, &ScopeView::OnCompositorKeyNavFocusChanged));
  key_nav_focus_connection_ = conn_manager_.Add(conn);

  if (scope_)
  {
    conn_manager_.Add(scope_->categories.changed.connect(sigc::mem_fun(this, &ScopeView::SetupCategories)));
    SetupCategories(scope->categories);

    conn_manager_.Add(scope_->results.changed.connect(sigc::mem_fun(this, &ScopeView::SetupResults)));
    SetupResults(scope->results);

    conn_manager_.Add(scope_->filters.changed.connect(sigc::mem_fun(this, &ScopeView::SetupFilters)));
    SetupFilters(scope->filters);

    neko_mode.changed.connect([this] (bool) { SetupCategories(scope_->categories); });

    scope_->connected.changed.connect([this](bool is_connected)
    {
      // We need to search again if we were reconnected after being connected before.
      if (scope_connected_ && !is_connected)
        search_on_next_connect_ = true;
      else if (is_connected && search_on_next_connect_)
      {
        search_on_next_connect_ = false;
        if (IsVisible())
          PerformSearch(search_string_, nullptr);
      }
      scope_connected_ = is_connected;
    });
  }

  ubus_manager_.RegisterInterest(UBUS_RESULT_VIEW_KEYNAV_CHANGED, [this] (GVariant* data) {
    // we get this signal when a result view keynav changes,
    // its a bad way of doing this but nux ABI needs to be broken
    // to do it properly
    nux::Geometry focused_pos;
    g_variant_get (data, "(iiii)", &focused_pos.x, &focused_pos.y, &focused_pos.width, &focused_pos.height);

    for (auto const& group : category_views_)
    {
      if (group->GetLayout() != nullptr)
      {
        auto expand_label = group->GetHeaderFocusableView();
        auto child = group->GetChildView();

        if ((child && child->HasKeyFocus()) ||
            (expand_label && expand_label->HasKeyFocus()))
        {
          focused_pos.x += child->GetGeometry().x;
          focused_pos.y += child->GetGeometry().y - FOCUSED_OFFSET.CP(scale());
          focused_pos.height += FOCUSED_OFFSET.CP(scale());
          scroll_view_->ScrollToPosition(focused_pos);
          break;
        }
      }
    }
  });

  OnVisibleChanged.connect([this] (nux::Area* area, bool visible) {
    scroll_view_->SetVisible(visible);

    if ((filters_expanded && visible) || !visible)
      fscroll_view_->SetVisible(visible);
  });
}

void ScopeView::SetupViews(nux::Area* show_filters)
{
  layout_ = new nux::HLayout(NUX_TRACKER_LOCATION);

  scroll_view_ = new ScopeScrollView(NUX_TRACKER_LOCATION);
  scroll_view_->scale = scale();
  scroll_view_->SetHorizontalMode(metro_mode_);
  layout_->AddView(scroll_view_);

  if (metro_mode_)
  {
    auto* hlay = new nux::HLayout(NUX_TRACKER_LOCATION);
    hlay->SetSpaceBetweenChildren(METRO_GROUP_GAP.CP(scale()));
    hlay->SetLeftAndRightPadding(RawPixel(12).CP(scale()), RawPixel(36).CP(scale()));
    hlay->SetTopAndBottomPadding(RawPixel(8).CP(scale()), RawPixel(14).CP(scale()));
    scroll_layout_ = hlay;
  }
  else
  {
    scroll_layout_ = new nux::VLayout(NUX_TRACKER_LOCATION);
  }
  scroll_view_->SetLayout(scroll_layout_);
  scroll_view_->SetRightArea(show_filters);
  scroll_view_->GetScrollbar()->queue_draw.connect([this](nux::View*) {
    if (scroll_layout_) scroll_layout_->QueueDraw();
  });
  if (auto* hsb = scroll_view_->GetHScrollbar())
  {
    hsb->queue_draw.connect([this](nux::View*) {
      if (scroll_layout_) scroll_layout_->QueueDraw();
    });
  }

  metro_info_hub_ = new MetroInfoHub(NUX_TRACKER_LOCATION);
  metro_info_hub_->scale = scale();
  if (metro_mode_)
  {
    scroll_layout_->AddView(metro_info_hub_.GetPointer(), 0, nux::MINOR_POSITION_START, nux::MINOR_SIZE_MATCHCONTENT);
  }
  UpdateMetroHubVisibility();

  no_results_ = new StaticCairoText("", NUX_TRACKER_LOCATION);
  no_results_->SetTextColor(nux::color::White);
  no_results_->SetVisible(false);
  no_results_->SetScale(scale);
  scroll_layout_->AddView(no_results_, 1, nux::MINOR_POSITION_CENTER, nux::MINOR_SIZE_MATCHCONTENT);

  fscroll_view_ = new ScopeScrollView(NUX_TRACKER_LOCATION);
  fscroll_view_->scale = scale();
  fscroll_view_->EnableVerticalScrollBar(true);
  fscroll_view_->EnableHorizontalScrollBar(false);
  fscroll_view_->SetVisible(false);
  fscroll_view_->SetUpArea(show_filters);
  layout_->AddView(fscroll_view_, 1);

  fscroll_layout_ = new nux::VLayout();
  fscroll_view_->SetLayout(fscroll_layout_);
  fscroll_view_->GetScrollbar()->queue_draw.connect(sigc::hide(sigc::mem_fun(fscroll_layout_, &nux::VLayout::QueueDraw)));

  filter_bar_ = new FilterBar();

  AddChild(filter_bar_);
  fscroll_layout_->AddView(filter_bar_, 0);

  SetLayout(layout_);

  UpdateScopeViewSize();
}

void ScopeView::UpdateScopeViewSize()
{
  dash::Style const& style = dash::Style::Instance();

  int right_padding = style.GetFilterViewRightPadding().CP(scale);
  int filter_width  = style.GetFilterBarWidth().CP(scale) +
                      style.GetFilterBarLeftPadding().CP(scale) +
                      style.GetFilterBarRightPadding().CP(scale);

  layout_->SetSpaceBetweenChildren(style.GetSpaceBetweenScopeAndFilters().CP(scale));

  fscroll_view_->SetMinimumWidth(filter_width + right_padding);
  fscroll_view_->SetMaximumWidth(filter_width + right_padding);
  filter_bar_->SetMinimumWidth(filter_width);
  filter_bar_->SetMaximumWidth(filter_width);
}

void ScopeView::UpdateScale(double scale)
{
  UpdateScopeViewSize();

  for (auto& group : category_views_)
    group->scale = scale;

  if (metro_info_hub_)
    metro_info_hub_->scale = scale;

  if (metro_mode_ && scroll_layout_)
  {
    scroll_layout_->SetSpaceBetweenChildren(METRO_GROUP_GAP.CP(scale));
    scroll_layout_->SetLeftAndRightPadding(RawPixel(12).CP(scale), RawPixel(36).CP(scale));
    scroll_layout_->SetTopAndBottomPadding(RawPixel(8).CP(scale), RawPixel(14).CP(scale));
    UpdateMetroRows();
  }

  scroll_view_->scale = scale;
  fscroll_view_->scale = scale;
  filter_bar_->scale = scale;
  no_results_->SetScale(scale);
}

int ScopeView::ComputeMetroRows() const
{
  if (Settings::Instance().form_factor() == FormFactor::NETBOOK)
    return 4;
  int avail_h = scroll_view_ ? scroll_view_->GetGeometry().height : 0;
  if (avail_h > 0)
  {
    int header_and_pad = RawPixel(76).CP(scale());
    int row_step = RawPixel(104).CP(scale()) + METRO_TILE_GAP_VERT.CP(scale());
    int fit = std::max(2, (avail_h - header_and_pad) / std::max(1, row_step));
    return std::max(2, std::min(4, fit));
  }
  return 3;
}

void ScopeView::UpdateMetroRows()
{
  if (!metro_mode_)
    return;
  int rows = ComputeMetroRows();
  for (auto const& group : category_views_)
  {
    if (auto* grid = dynamic_cast<ResultViewGrid*>(group->GetChildView()))
      grid->metro_rows = rows;
  }
  QueueRelayout();
  QueueDraw();
}

void ScopeView::UpdateMetroHubVisibility()
{
  if (!metro_info_hub_)
    return;

  bool is_hub_scope = !scope_ || scope_->id() == "home.scope" || scope_->id() == "applications.scope";
  bool show = metro_mode_ && Settings::Instance().dash_metro_info_tiles() && search_string_.empty() && is_hub_scope;
  if (metro_info_hub_->IsVisible() != show)
  {
    metro_info_hub_->SetVisible(show);
    QueueRelayout();
    QueueDraw();
  }
}

void ScopeView::ConfigureGroupRenderer(PlacesGroup::Ptr const& group, bool is_social)
{
  auto* results_view = dynamic_cast<ResultViewGrid*>(group->GetChildView());
  if (!results_view)
    return;

  group->SetMetroMode(metro_mode_);
  if (metro_mode_)
  {
    results_view->metro_mode = true;
    results_view->metro_rows = ComputeMetroRows();
    results_view->horizontal_spacing = METRO_TILE_GAP_HORIZ.CP(scale());
    results_view->vertical_spacing = METRO_TILE_GAP_VERT.CP(scale());
    results_view->padding = RawPixel(2).CP(scale());
    results_view->SetModelRenderer(new ResultRendererMetroTile(NUX_TRACKER_LOCATION, neko_mode()));
    results_view->expanded = true;
  }
  else
  {
    results_view->metro_mode = false;
    results_view->padding = 0;
    if (is_social)
    {
      results_view->SetModelRenderer(new ResultRendererHorizontalTile(NUX_TRACKER_LOCATION));
      results_view->horizontal_spacing = CARD_VIEW_GAP_HORIZ.CP(scale());
      results_view->vertical_spacing = CARD_VIEW_GAP_VERT.CP(scale());
    }
    else
    {
      results_view->SetModelRenderer(new ResultRendererTile(NUX_TRACKER_LOCATION, neko_mode()));
      results_view->horizontal_spacing = 0;
      results_view->vertical_spacing = 0;
    }
    results_view->expanded = group->GetExpanded();
  }
}

void ScopeView::ApplyLayoutMode(bool metro)
{
  if (metro_mode_ == metro)
    return;

  metro_mode_ = metro;

  if (scroll_layout_)
  {
    scroll_layout_->RemoveChildObject(no_results_);
    if (metro_info_hub_)
      scroll_layout_->RemoveChildObject(metro_info_hub_.GetPointer());
    for (auto const& group : category_views_)
      scroll_layout_->RemoveChildObject(group.GetPointer());
  }

  if (metro_mode_)
  {
    auto* hlay = new nux::HLayout(NUX_TRACKER_LOCATION);
    hlay->SetSpaceBetweenChildren(METRO_GROUP_GAP.CP(scale()));
    hlay->SetLeftAndRightPadding(RawPixel(12).CP(scale()), RawPixel(36).CP(scale()));
    hlay->SetTopAndBottomPadding(RawPixel(8).CP(scale()), RawPixel(14).CP(scale()));
    scroll_layout_ = hlay;
  }
  else
  {
    scroll_layout_ = new nux::VLayout(NUX_TRACKER_LOCATION);
  }

  scroll_view_->SetLayout(scroll_layout_);
  scroll_view_->SetHorizontalMode(metro_mode_);

  if (metro_mode_ && metro_info_hub_)
  {
    metro_info_hub_->Refresh();
    scroll_layout_->AddView(metro_info_hub_.GetPointer(), 0, nux::MINOR_POSITION_START, nux::MINOR_SIZE_MATCHCONTENT);
  }
  UpdateMetroHubVisibility();

  scroll_layout_->AddView(no_results_, 1, nux::MINOR_POSITION_CENTER, nux::MINOR_SIZE_MATCHCONTENT);

  for (unsigned int desired_category_index : category_order_)
  {
    if (category_views_.size() <= desired_category_index)
      continue;
    auto const& group = category_views_[desired_category_index];
    bool is_social = social_categories_.count(group) ? social_categories_[group] : false;
    ConfigureGroupRenderer(group, is_social);
    if (metro_mode_)
    {
      scroll_layout_->AddView(group.GetPointer(), 0, nux::MINOR_POSITION_START, nux::MINOR_SIZE_MATCHCONTENT);
    }
    else
    {
      scroll_layout_->AddView(group.GetPointer(), 0, nux::MINOR_POSITION_START, nux::MINOR_SIZE_FULL);
    }
  }

  QueueCategoryCountsCheck();
  QueueRelayout();
  QueueDraw();
}

void ScopeView::SetupCategories(Categories::Ptr const& categories)
{
  conn_manager_.RemoveAndClear(&category_added_connection_);
  conn_manager_.RemoveAndClear(&category_changed_connection_);
  conn_manager_.RemoveAndClear(&category_removed_connection_);

  if (!categories)
    return;

  QueueCategoryCountsCheck();

  auto conn = categories->category_added.connect(sigc::mem_fun(this, &ScopeView::OnCategoryAdded));
  category_added_connection_ = conn_manager_.Add(conn);
  conn = categories->category_changed.connect(sigc::mem_fun(this, &ScopeView::OnCategoryChanged));
  category_changed_connection_ = conn_manager_.Add(conn);
  conn = categories->category_removed.connect(sigc::mem_fun(this, &ScopeView::OnCategoryRemoved));
  category_removed_connection_ = conn_manager_.Add(conn);

  categories->model.changed.connect(sigc::hide([this]() { ClearCategories(); }));

  ClearCategories();
  for (unsigned int i = 0; i < categories->count(); ++i)
    OnCategoryAdded(categories->RowAtIndex(i));

  scope_->category_order.changed.connect(sigc::mem_fun(this, &ScopeView::OnCategoryOrderChanged));
}


void ScopeView::OnCategoryOrderChanged(std::vector<unsigned int> const& order)
{
  LOG_DEBUG(logger) << "Reordering categories for " << scope_->name();

  //////////////////////////////////////////////////
  // Find the current focus category position && result index
  // This is to keep the focus in the same place if categories are being added/removed/reordered
  PushResultFocus("reorder");
  auto key_nav_focus_conn = conn_manager_.Get(key_nav_focus_connection_);
  key_nav_focus_conn.block(true);
  //////////////////////////////////////////////////

  category_order_ = order;

  for (auto const& group : category_views_)
    scroll_layout_->RemoveChildObject(group.GetPointer());

  if (scope_)
  {
    // there should be ~10 categories, so this shouldn't be too big of a deal
    for (unsigned i = 0; i < category_order_.size(); i++)
    {
      unsigned int desired_category_index = category_order_[i];

      if (category_views_.size() <= desired_category_index)
        continue;

      if (metro_mode_)
        scroll_layout_->AddView(category_views_[desired_category_index].GetPointer(), 0,
                                nux::MINOR_POSITION_START, nux::MINOR_SIZE_MATCHCONTENT);
      else
        scroll_layout_->AddView(category_views_[desired_category_index].GetPointer(), 0);
    }
  }

  //////////////////////////////////////////////////
  // Update current focus category position && result index
  // This is to keep the focus in the same place if categories are being added/removed/reordered
  PopResultFocus("reorder");
  key_nav_focus_conn.block(false);
  //////////////////////////////////////////////////

  QueueRelayout();
}

void ScopeView::SetupResults(Results::Ptr const& results)
{
  conn_manager_.RemoveAndClear(&result_added_connection_);
  conn_manager_.RemoveAndClear(&result_removed_connection_);

  if (!results)
    return;

  auto conn = results->result_added.connect(sigc::mem_fun(this, &ScopeView::OnResultAdded));
  result_added_connection_ = conn_manager_.Add(conn);
  conn = results->result_removed.connect(sigc::mem_fun(this, &ScopeView::OnResultRemoved));
  result_removed_connection_ = conn_manager_.Add(conn);

  results->model.changed.connect([this] (glib::Object<DeeModel> model)
  {
    for (unsigned int i = 0; i < category_views_.size(); ++i)
    {
      ResultView* result_view = GetResultViewForCategory(i);
      if (result_view)
      {
        result_view->SetResultsModel(scope_->GetResultsForCategory(i));
      }
    }
  });

  for (unsigned int i = 0; i < results->count(); ++i)
    OnResultAdded(results->RowAtIndex(i));
}

void ScopeView::SetupFilters(Filters::Ptr const& filters)
{
  conn_manager_.RemoveAndClear(&filter_added_connection_);
  conn_manager_.RemoveAndClear(&filter_removed_connection_);

  if (!filters)
    return;

  auto conn = filters->filter_added.connect(sigc::mem_fun(this, &ScopeView::OnFilterAdded));
  filter_added_connection_ = conn_manager_.Add(conn);
  conn = filters->filter_removed.connect(sigc::mem_fun(this, &ScopeView::OnFilterRemoved));
  filter_removed_connection_ = conn_manager_.Add(conn);

  auto clear_filters = [this] ()
  {
    auto conn = conn_manager_.Get(filter_removed_connection_);
    bool blocked = conn.block(true);

    filter_bar_->ClearFilters();

    conn.block(blocked);
  };

  filters->model.changed.connect(sigc::hide(clear_filters));

  clear_filters();
  for (unsigned int i = 0; i < filters->count(); ++i)
    OnFilterAdded(filters->FilterAtIndex(i));
}

void ScopeView::OnCategoryAdded(Category const& category)
{
  if (category.index == static_cast<unsigned>(-1))
    return;

  std::string const& name = category.name;
  std::string const& icon_hint = category.icon_hint;
  std::string const& renderer_name = category.renderer_name;
  unsigned index = category.index;
  bool reset_filter_models = index < category_views_.size();

  LOG_DEBUG(logger) << "Category added '" << (scope_ ? scope_->name() : "unknown") << "': "
                    << name
                    << "[" << category.id() << "] "
                    << "(" << icon_hint
                    << ", " << renderer_name
                    << ", " << index << ")";

  //////////////////////////////////////////////////
  // Find the current focus category position && result index
  // This is to keep the focus in the same place if categories are being added/removed/reordered
  PushResultFocus("add");
  auto key_nav_focus_conn = conn_manager_.Get(key_nav_focus_connection_);
  key_nav_focus_conn.block(true);
  //////////////////////////////////////////////////

  PlacesGroup::Ptr group(CreatePlacesGroup(category));
  AddChild(group.GetPointer());
  group->SetName(name);
  group->SetIcon(icon_hint);
  group->SetExpanded(false);
  group->SetVisible(false);
  group->scale = scale();

  int view_index = category_order_.size();
  auto find_view_index = std::find(category_order_.begin(), category_order_.end(), index);
  if (find_view_index == category_order_.end())
  {
    category_order_.push_back(index);
  }
  else
  {
    view_index = find_view_index - category_order_.begin();
  }

  category_views_.insert(category_views_.begin() + index, group);

  group->expanded.connect(sigc::mem_fun(this, &ScopeView::OnGroupExpanded));

  /* Reset result count */
  counts_[group] = 0;

  auto* results_view = new ResultViewGrid(NUX_TRACKER_LOCATION);
  bool is_social = (category.GetContentType() == "social" && category.renderer_name == "default");
  social_categories_[group] = is_social;

  if (metro_mode_)
  {
    group->SetMetroMode(true);
    results_view->metro_mode = true;
    results_view->metro_rows = ComputeMetroRows();
    results_view->horizontal_spacing = METRO_TILE_GAP_HORIZ.CP(scale());
    results_view->vertical_spacing = METRO_TILE_GAP_VERT.CP(scale());
    results_view->padding = RawPixel(2).CP(scale());
    results_view->SetModelRenderer(new ResultRendererMetroTile(NUX_TRACKER_LOCATION, neko_mode()));
  }
  else if (is_social)
  {
    results_view->SetModelRenderer(new ResultRendererHorizontalTile(NUX_TRACKER_LOCATION));
    results_view->horizontal_spacing = CARD_VIEW_GAP_HORIZ.CP(scale());
    results_view->vertical_spacing   = CARD_VIEW_GAP_VERT.CP(scale());
  }
  else
  {
    results_view->SetModelRenderer(new ResultRendererTile(NUX_TRACKER_LOCATION, neko_mode()));
  }

  if (scope_)
  {
    results_view->unique_id = name + scope_->name();
    results_view->expanded = metro_mode_;

    if (scope_->id() == "applications.scope" ||
        (scope_->id() == "home.scope" && category.id() == "applications.scope"))
    {
      results_view->default_click_activation = ResultView::ActivateType::DIRECT;
    }

    results_view->ResultActivated.connect([this, results_view] (LocalResult const& local_result, ResultView::ActivateType type, GVariant* data)
    {
      result_activated.emit(type, local_result, data, results_view->unique_id());

      switch (type)
      {
        case ResultView::ActivateType::DIRECT:
        {
          scope_->Activate(local_result, nullptr, cancellable_);
        } break;
        case ResultView::ActivateType::PREVIEW:
        {
          scope_->Preview(local_result, nullptr, cancellable_);
        } break;
        default: break;
      };
    });

    /* Set up filter model for this category */
    Results::Ptr results_model = scope_->GetResultsForCategory(index);
    counts_[group] = results_model ? results_model->count() : 0;

    results_view->SetResultsModel(results_model);
  }

  group->SetChildView(results_view);

  /* We need the full range of method args so we can specify the offset
   * of the group into the layout */
  if (metro_mode_)
  {
    scroll_layout_->AddView(group.GetPointer(), 0, nux::MinorDimensionPosition::MINOR_POSITION_START,
                            nux::MinorDimensionSize::MINOR_SIZE_MATCHCONTENT, 100.0f);
  }
  else
  {
    scroll_layout_->AddView(group.GetPointer(), 0, nux::MinorDimensionPosition::MINOR_POSITION_START,
                            nux::MinorDimensionSize::MINOR_SIZE_FULL, 100.0f,
                            (nux::LayoutPosition)view_index);
  }

  //////////////////////////////////////////////////
  // Update current focus category position && result index
  // This is to keep the focus in the same place if categories are being added/removed/reordered
  PopResultFocus("add");
  key_nav_focus_conn.block(false);
  //////////////////////////////////////////////////

  if (reset_filter_models)
  {
    QueueReinitializeFilterCategoryModels(index);
  }

  QueueCategoryCountsCheck();
}

void ScopeView::OnCategoryChanged(Category const& category)
{
  if (category_views_.size() <= category.index)
    return;

  PlacesGroup::Ptr const& group = category_views_[category.index];

  group->SetName(category.name);
  group->SetIcon(category.icon_hint);

  QueueCategoryCountsCheck();
}

void ScopeView::OnCategoryRemoved(Category const& category)
{
  unsigned index = category.index;

  if (index == unsigned(-1) || category_views_.size() <= index)
    return;

  std::string const& name = category.name;
  std::string const& icon_hint = category.icon_hint;
  std::string const&renderer_name = category.renderer_name;
  bool reset_filter_models = index < category_views_.size()-1;

  LOG_DEBUG(logger) << "Category removed '" << (scope_ ? scope_->name() : "unknown") << "': "
                    << name
                    << "(" << icon_hint
                    << ", " << renderer_name
                    << ", " << index << ")";

  auto category_pos = category_views_.begin() + index;
  PlacesGroup::Ptr group = *category_pos;

  if (last_expanded_group_ == group)
    last_expanded_group_.Release();

  //////////////////////////////////////////////////
  // Find the current focus category position && result index
  // This is to keep the focus in the same place if categories are being added/removed/reordered
  PushResultFocus("remove");
  auto key_nav_focus_conn = conn_manager_.Get(key_nav_focus_connection_);
  key_nav_focus_conn.block(true);
  //////////////////////////////////////////////////

  counts_.erase(group);
  social_categories_.erase(group);
  category_views_.erase(category_pos);

  // remove from order
  auto order_pos = std::find(category_order_.begin(), category_order_.end(), index);
  if (order_pos != category_order_.end())
    category_order_.erase(order_pos);

  scroll_layout_->RemoveChildObject(group.GetPointer());
  RemoveChild(group.GetPointer());

  //////////////////////////////////////////////////
  // Update current focus category position && result index
  // This is to keep the focus in the same place if categories are being added/removed/reordered
  PopResultFocus("remove");
  key_nav_focus_conn.block(false);
  //////////////////////////////////////////////////

  QueueRelayout();
  if (reset_filter_models)
  {
    QueueReinitializeFilterCategoryModels(index);
  }
}

void ScopeView::ClearCategories()
{
  for (auto const& group : category_views_)
  {
    RemoveChild(group.GetPointer());
    scroll_layout_->RemoveChildObject(group.GetPointer());
  }

  counts_.clear();
  social_categories_.clear();
  category_views_.clear();
  last_expanded_group_.Release();
  QueueRelayout();
}

void ScopeView::QueueReinitializeFilterCategoryModels(unsigned int start_category_index)
{
  if (!scope_)
    return;

  Categories::Ptr category_model = scope_->categories();
  unsigned int category_count = 0;
  if (!category_model || (category_count=category_model->count()) <= start_category_index)
    return;

  if (category_views_.size() <= (start_category_index + 1))
    return;

  /* Scope is reodering the categories, and since their category index is based
   * on the row position in the model, we need to re-initialize the category result
   * models if we got insert and not an append */
  for (auto iter = category_views_.begin() + start_category_index +1, end = category_views_.end(); iter != end; ++iter)
  {
    ResultView* result_view = (*iter)->GetChildView();
    if (result_view)
      result_view->SetResultsModel(Results::Ptr());
  }

  if (last_good_filter_model_ == -1 || static_cast<int>(start_category_index) < last_good_filter_model_)
  {
    last_good_filter_model_ = static_cast<int>(start_category_index);
  }
  if (!fix_filter_models_idle_)
  {
    fix_filter_models_idle_.reset(new glib::Idle(sigc::mem_fun(this, &ScopeView::ReinitializeCategoryResultModels), glib::Source::Priority::HIGH));
  }
}

bool ScopeView::ReinitializeCategoryResultModels()
{
  if (!scope_)
    return false;

  if (last_good_filter_model_ < 0)
    return false;

  if (category_views_.size() > static_cast<unsigned int>(last_good_filter_model_)+1)
  {
    unsigned int category_index =  static_cast<unsigned int>(last_good_filter_model_) +1;
    for (auto iter = category_views_.begin() + category_index, end = category_views_.end(); iter != end; ++iter, category_index++)
    {
      ResultView* result_view = (*iter)->GetChildView();
      if (result_view)
        result_view->SetResultsModel(scope_->GetResultsForCategory(category_index));
    }
  }

  last_good_filter_model_ = -1;
  fix_filter_models_idle_.reset();
  return false;
}

ResultView* ScopeView::GetResultViewForCategory(unsigned int category_index)
{
  if (category_views_.size() <= category_index)
    return nullptr;

  auto category_pos = category_views_.begin() + category_index;
  PlacesGroup::Ptr group = *category_pos;
  return static_cast<ResultView*>(group->GetChildView());
}

void ScopeView::OnResultAdded(Result const& result)
{
  // category not added yet.
  if (category_views_.size() <= result.category_index)
    return;

  std::string uri = result.uri;
  LOG_TRACE(logger) << "Result added '" << (scope_ ? scope_->name() : "unknown") << "': " << uri;

  counts_[category_views_[result.category_index]]++;
  // make sure we don't display the no-results-hint if we do have results
  CheckNoResults(glib::HintsMap());

  QueueCategoryCountsCheck();
}

void ScopeView::OnResultRemoved(Result const& result)
{
  // category not added yet.
  if (category_views_.size() <= result.category_index)
    return;

  std::string uri = result.uri;
  LOG_TRACE(logger) << "Result removed '" << (scope_ ? scope_->name() : "unknown") << "': " << uri;

  counts_[category_views_[result.category_index]]--;
  // make sure we don't display the no-results-hint if we do have results
  CheckNoResults(glib::HintsMap());

  QueueCategoryCountsCheck();
}

void ScopeView::CheckNoResults(glib::HintsMap const& hints)
{
  gint count = scope_->results() ? scope_->results()->count() : 0;

  if (count == 0)
  {
    std::stringstream markup;
    glib::HintsMap::const_iterator it;

    it = hints.find("no-results-hint");
    markup << "<span size='larger' weight='bold'>";

    if (it != hints.end())
      markup << it->second.GetString();
    else
      markup << _("Sorry, there is nothing that matches your search.");

    markup << "</span>";

    LOG_DEBUG(logger) << "The no-result-hint is: " << markup.str();

    scroll_layout_->SetContentDistribution(nux::MAJOR_POSITION_CENTER);

    no_results_active_ = true;
    no_results_->SetText(markup.str());
    no_results_->SetVisible(true);
  }
  else if (count && no_results_active_)
  {
    scroll_layout_->SetContentDistribution(nux::MAJOR_POSITION_START);

    no_results_active_ = false;
    no_results_->SetText("");
    no_results_->SetVisible(false);
  }
}

void ScopeView::QueueCategoryCountsCheck()
{
  if (!model_updated_timeout_)
  {
    model_updated_timeout_.reset(new glib::Idle([this] () {
      // Check if all results so far are from one category
      // If so, then expand that category.
      CheckCategoryCounts();
      model_updated_timeout_.reset();
      return false;
    }, glib::Source::Priority::HIGH));
  }
}

void ScopeView::CheckCategoryCounts()
{
  int number_of_displayed_categories = 0;

  PlacesGroup::Ptr new_expanded_group;

  PushResultFocus("count check");

  for (auto category_index : category_order_)
  {
    if (category_views_.size() <= category_index)
     continue;

    PlacesGroup::Ptr const& group = category_views_[category_index];

    group->SetCounts(counts_[group]);
    group->SetVisible(counts_[group] > 0);

    if (counts_[group] > 0)
    {
      ++number_of_displayed_categories;
      new_expanded_group = group;
    }
  }

  if (last_expanded_group_ and last_expanded_group_ != new_expanded_group) {
    last_expanded_group_->PopExpanded();
    last_expanded_group_ = nullptr;
  }

  if (new_expanded_group and number_of_displayed_categories <= 2)
  {
    new_expanded_group->PushExpanded();
    new_expanded_group->SetExpanded(true);
    last_expanded_group_ = new_expanded_group;
  }

  PopResultFocus("count check");
}

void ScopeView::HideResultsMessage()
{
  if (no_results_active_)
  {
    scroll_layout_->SetContentDistribution(nux::MAJOR_POSITION_START);
    no_results_active_ = false;
    no_results_->SetText("");
    no_results_->SetVisible(false);
  }
}

bool ScopeView::PerformSearch(std::string const& search_query, SearchCallback const& callback)
{
  if (search_string_ != search_query)
  {
    for (auto const& group : category_views_)
      group->SetExpanded(false);
  }

  search_string_ = search_query;
  UpdateMetroHubVisibility();
  if (scope_)
  {
    // 150ms to hide the no reults message if its take a while to return results
    hide_message_delay_.reset(new glib::Timeout(150, [this] () {
      HideResultsMessage();
      return false;
    }));

    // cancel old search.
    search_cancellable_.Renew();

    scope_->Search(search_query, [this, callback] (std::string const& search_string, glib::HintsMap const& hints, glib::Error const& err)
    {
      if (err && !scope_connected_)
      {
        // if we've failed a search due to connection issue, we need to try again when we re-connect
        search_on_next_connect_ = true;
      }

      CheckNoResults(hints);
      hide_message_delay_.reset();
      if (callback)
        callback(scope_->id(), search_string, err);
    }, search_cancellable_);
    return true;
  }
  return false;
}

void ScopeView::OnGroupExpanded(PlacesGroup* group)
{
  ResultViewGrid* grid = static_cast<ResultViewGrid*>(group->GetChildView());
  grid->expanded = metro_mode_ ? true : group->GetExpanded();

  QueueRelayout();
}

void ScopeView::CheckScrollBarState()
{
  if (metro_mode_)
  {
    scroll_view_->EnableVerticalScrollBar(false);
    scroll_view_->EnableHorizontalScrollBar(scroll_layout_->GetWidth() > scroll_view_->GetWidth());
    return;
  }

  scroll_view_->EnableHorizontalScrollBar(false);
  if (scroll_layout_->GetHeight() > scroll_view_->GetHeight())
  {
    scroll_view_->EnableVerticalScrollBar(true);
  }
  else
  {
    scroll_view_->EnableVerticalScrollBar(false);
  }
}

void ScopeView::OnFilterAdded(Filter::Ptr filter)
{
  filter_bar_->AddFilter(filter);
  can_refine_search = true;
}

void ScopeView::OnFilterRemoved(Filter::Ptr filter)
{
  filter_bar_->RemoveFilter(filter);
}

void ScopeView::OnViewTypeChanged(ScopeViewType view_type)
{
  if (!scope_)
    return;

  scope_->view_type = view_type;
}

void ScopeView::OnScopeFilterExpanded(bool expanded)
{
  if (fscroll_view_->IsVisible() != expanded)
  {
    fscroll_view_->SetVisible(expanded);
    QueueRelayout();
  }

  for (auto const& category_view : category_views_)
    category_view->SetFiltersExpanded(expanded);
}

void ScopeView::Draw(nux::GraphicsEngine& graphics_engine, bool force_draw)
{
  if (RedirectedAncestor())
    graphics::ClearGeometry(GetGeometry());
}

void ScopeView::DrawContent(nux::GraphicsEngine& graphics_engine, bool force_draw)
{
  nux::Geometry const& geo = GetGeometry();
  graphics_engine.PushClippingRectangle(geo);
  CheckScrollBarState();

  if (!IsFullRedraw() && RedirectedAncestor())
  {
    if (filter_bar_ && filter_bar_->IsVisible() && filter_bar_->IsRedrawNeeded())
      graphics::ClearGeometry(filter_bar_->GetGeometry());
    else if (no_results_ && no_results_->IsVisible() && no_results_->IsRedrawNeeded())
      graphics::ClearGeometry(no_results_->GetGeometry());
  }

  if (metro_mode_)
  {
    int desired_rows = ComputeMetroRows();
    for (auto const& group : category_views_)
    {
      if (auto* grid = dynamic_cast<ResultViewGrid*>(group->GetChildView()))
      {
        if (grid->metro_rows() != desired_rows)
          grid->metro_rows = desired_rows;
      }
    }
  }

  layout_->ProcessDraw(graphics_engine, force_draw);
  graphics_engine.PopClippingRectangle();
}

Scope::Ptr ScopeView::scope() const
{
  return scope_;
}

nux::Area* ScopeView::fscroll_view() const
{
  return fscroll_view_;
}

int ScopeView::GetNumRows()
{
  int num_rows = 0;
  for (PlacesGroup::Ptr const& group : category_views_)
  {
    if (group->IsVisible() && group->GetChildView())
    {
      num_rows += 1; // The category header

      if (group->GetExpanded())
      {
        int result_rows = 0, result_columns = 0;
        group->GetChildView()->GetResultDimensions(result_rows, result_columns);
        num_rows += result_rows;
      }
      else
        num_rows += 1;
    }
  }

  return num_rows;
}

void ScopeView::AboutToShow()
{
  if (metro_mode_)
  {
    UpdateMetroRows();
    UpdateMetroHubVisibility();
    if (metro_info_hub_)
      metro_info_hub_->Refresh();
  }
  JumpToTop();
  OnScopeFilterExpanded(filters_expanded);
}

void ScopeView::JumpToTop()
{
  if (metro_mode_)
    scroll_view_->ResetScrollToLeft();
  else
    scroll_view_->ScrollToPosition(nux::Geometry(0, 0, 0, 0));
}

void ScopeView::PerformPageNavigation(ScrollDir dir)
{
  if (metro_mode_)
    scroll_view_->PerformHorizontalPage(dir);
  else
    scroll_view_->page_direction.emit(dir);
}

void ScopeView::ActivateFirst()
{
  if (!scope_)
    return;

  Results::Ptr results = scope_->results;
  if (results->count())
  {
    // the first displayed category might not be category_views_[0]
    for (auto iter = category_order_.begin(); iter != category_order_.end(); ++iter)
    {
      unsigned int category_index = *iter;
      if (category_views_.size() <= category_index)
       continue;
      PlacesGroup::Ptr group = category_views_[category_index];

      ResultView* result_view = group->GetChildView();
      if (result_view == nullptr) continue;

      auto it = result_view->GetIteratorAtRow(0);
      if (!it.IsLast())
      {
        Result result(*it);
        result_view->Activate(result, result_view->GetIndexForLocalResult(result), ResultView::ActivateType::DIRECT);
        return;
      }
    }

    // Fallback
    Result result = results->RowAtIndex(0);
    if (result.uri != "")
    {
      result_activated.emit(ResultView::ActivateType::DIRECT, LocalResult(result), nullptr, "");
      scope_->Activate(result);
    }
  }
}

// Keyboard navigation
bool ScopeView::AcceptKeyNavFocus()
{
  return false;
}

void ScopeView::ForceCategoryExpansion(std::string const& view_id, bool expand)
{
  for (auto const& group : category_views_)
  {
    if (group->GetChildView()->unique_id == view_id)
    {
      if (expand)
      {
        group->PushExpanded();
        group->SetExpanded(true);
      }
      else
      {
        group->PopExpanded();
      }
    }
  }
}

void ScopeView::SetResultsPreviewAnimationValue(float preview_animation)
{
  for (auto const& group : category_views_)
    group->SetResultsPreviewAnimationValue(preview_animation);
}

void ScopeView::EnableResultTextures(bool enable_result_textures)
{
  scroll_view_->EnableScrolling(!enable_result_textures);

  for (auto const& group : category_views_)
  {
    ResultView* result_view = group->GetChildView();
    if (result_view)
    {
      result_view->enable_texture_render = enable_result_textures;
    }
  }
}

std::vector<ResultViewTexture::Ptr> ScopeView::GetResultTextureContainers()
{
  // iterate in visual order
  std::vector<ResultViewTexture::Ptr> textures;

  for (auto iter = category_order_.begin(); iter != category_order_.end(); ++iter)
  {
    unsigned int category_index = *iter;
    if (category_views_.size() <= category_index)
     continue;
    PlacesGroup::Ptr cateogry_view = category_views_[category_index];

    if (!cateogry_view || !cateogry_view->IsVisible())
      continue;

    ResultView* result_view = cateogry_view->GetChildView();
    if (result_view)
    {
      // concatenate textures
      std::vector<ResultViewTexture::Ptr> const& category_textures = result_view->GetResultTextureContainers();
      for (auto iter2 = category_textures.begin(); iter2 != category_textures.end(); ++iter2)
      {
        ResultViewTexture::Ptr const& result_texture = *iter2;
        result_texture->category_index = category_index;
        textures.push_back(result_texture);
      }
    }
  }
  return textures;
}

void ScopeView::RenderResultTexture(ResultViewTexture::Ptr const& result_texture)
{
  ResultView* result_view = GetResultViewForCategory(result_texture->category_index);
  if (result_view)
    result_view->RenderResultTexture(result_texture);
}

void ScopeView::PushFilterExpansion(bool expand)
{
  filter_expansion_pushed_ = filters_expanded;
  filters_expanded = expand;
}

void ScopeView::PopFilterExpansion()
{
  filters_expanded = GetPushedFilterExpansion();
}

bool ScopeView::GetPushedFilterExpansion() const
{
  return filter_expansion_pushed_;
}

PlacesGroup::Ptr ScopeView::CreatePlacesGroup(Category const& category)
{
  return PlacesGroup::Ptr(new PlacesGroup(dash::Style::Instance()));
}

ScopeView::CategoryGroups ScopeView::GetOrderedCategoryViews() const
{
  CategoryGroups category_view_ordered;
  for (auto const& category_index : category_order_)
  {
    if (category_views_.size() <= category_index)
      continue;

    PlacesGroup::Ptr const& group = category_views_[category_index];
    category_view_ordered.push_back(group);
  }
  return category_view_ordered;
}

// Introspectable
std::string ScopeView::GetName() const
{
  return "ScopeView";
}

void ScopeView::AddProperties(debug::IntrospectionData& introspection)
{
  introspection
    .add("name", scope_->id)
    .add("scope-name", scope_->name)
    .add("visible", IsVisible())
    .add("no-results-active", no_results_active_);
}

void ScopeView::OnCompositorKeyNavFocusChanged(nux::Area* area, bool has_focus, nux::KeyNavDirection)
{
  if (!IsVisible())
    return;

  LOG_DEBUG(focus_logger) << "Global focus changed to  " << (area ? area->Type().name : "NULL");

  if (area && has_focus)
  {
    // If we've change the focus to a places group child, then we need to update it's focus.
    bool found_group = false;
    while(area)
    {
      if (area->Type().IsDerivedFromType(PlacesGroup::StaticObjectType))
      {
        found_group = true;
        break;
      }
      // opimise to break out if we reach this level as it will never be a group.
      else if (area == this)
        break;
      area = area->GetParentObject();
    }

    if (!found_group && current_focus_category_position_ != -1)
    {
      LOG_DEBUG(focus_logger) << "Resetting focus for position " << current_focus_category_position_;
      current_focus_category_position_ = -1;
      current_focus_variant_ = nullptr;
    }
  }
}

void ScopeView::PushResultFocus(const char* reason)
{
  int current_category_position = 0;
  for (auto iter = category_order_.begin(); iter != category_order_.end(); ++iter)
  {
    unsigned category_index = *iter;
    if (category_views_.size() <= category_index)
      continue;
    PlacesGroup::Ptr group = category_views_[category_index];
    if (!group || !group->IsVisible())
      continue;

    nux::Area* focus_area = nux::GetWindowCompositor().GetKeyFocusArea();
    while(focus_area)
    {
      if (focus_area == group.GetPointer())
      {
        current_focus_category_position_ = current_category_position;
        current_focus_variant_ = group->GetCurrentFocus();
        LOG_DEBUG(focus_logger) << "Saving focus for position " << current_focus_category_position_ << " due to '" << reason << "'";
        break;
      }
      // opimise to break out if we reach this level as it will never be a group.
      else if (focus_area == this)
        break;
      focus_area = focus_area->GetParentObject();
    }
    current_category_position++;
  }
}

void ScopeView::PopResultFocus(const char* reason)
{
  int current_category_position = 0;
  for (auto iter = category_order_.begin(); iter != category_order_.end(); ++iter)
  {
    unsigned category_index = *iter;
    if (category_views_.size() <= category_index)
      continue;
    PlacesGroup::Ptr group = category_views_[category_index];
    if (!group || !group->IsVisible())
      continue;

    if (current_category_position == current_focus_category_position_)
    {
      group->SetCurrentFocus(current_focus_variant_);
      LOG_DEBUG(focus_logger) << "Restoring focus for position " << current_focus_category_position_ << " due to '" << reason << "'";
      break;
    }
    current_category_position++;
  }
}

}
}
