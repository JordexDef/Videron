#import <AppKit/AppKit.h>
#include <stdbool.h>

// Read the user's current preference without changing the app's saved choice.
bool videron_display_reduce_motion(void) {
    @autoreleasepool {
        return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
    }
}
