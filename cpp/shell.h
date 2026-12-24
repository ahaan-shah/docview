#pragma once
#include "rust/cxx.h"
#include <cstdint>

struct App;

/// Open the window and run until it closes.
std::int32_t run_shell(rust::Box<App> app);
/// Have the main thread call App::pump soon. Callable from any thread.
void wake();
