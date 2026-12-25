#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>

// Called only on Videron's input worker after the user starts a test.
// The system dialog and its completion handler do not depend on this thread.
int videron_microphone_access(void) {
    @autoreleasepool {
        if (@available(macOS 10.14, *)) {
            // TCC can terminate unbundled builds lacking a usage explanation.
            id text = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"NSMicrophoneUsageDescription"];
            if (![text isKindOfClass:[NSString class]] ||
                ![[text stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]] length]) {
                return 2;
            }
            AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
            if (status == AVAuthorizationStatusNotDetermined) {
                dispatch_semaphore_t ready = dispatch_semaphore_create(0);
                // ARC keeps the semaphore alive even if the answer comes after timeout.
                [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                         completionHandler:^(BOOL granted) {
                    (void)granted;
                    dispatch_semaphore_signal(ready);
                }];
                if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC))) {
                    return 3;
                }
                status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
            }
            return status == AVAuthorizationStatusAuthorized ? 0 : 1;
        }
        return 2;
    }
}
