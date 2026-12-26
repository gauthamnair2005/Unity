// -*- Mode: C++; indent-tabs-mode: nil; tab-width: 2 -*-
#include "DebugDBusInterface.h"
#include "Introspectable.h"

namespace unity
{
namespace debug
{

struct DebugDBusInterface::Impl
{
  explicit Impl(Introspectable* root) : introspection_root_(root) {}
  Introspectable* introspection_root_;
};

DebugDBusInterface::DebugDBusInterface(Introspectable* root)
  : impl_(new DebugDBusInterface::Impl(root))
{}

DebugDBusInterface::~DebugDBusInterface()
{}

} // debug namespace
} // unity namespace
