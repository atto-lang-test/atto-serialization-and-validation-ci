#include <handle_plan.hpp>
#include <cstring>

extern "C" size_t atto_c_plan(const char *src, size_t size, char *out, size_t limit) noexcept {
    try {
        std::string plan;
        if (!atto_native::handle_plan({src, size}, plan) || plan.size() > limit) return 0;
        std::memcpy(out, plan.data(), plan.size());
        return plan.size();
    } catch (...) {
        return 0;
    }
}

#include <fcntl.h>
extern "C" int atto_c_source_flags() noexcept {
    return O_NONBLOCK | O_NOFOLLOW | O_NOCTTY;
}
