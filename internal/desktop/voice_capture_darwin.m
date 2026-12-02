//go:build darwin && cgo

#import <Foundation/Foundation.h>
#import <AVFoundation/AVFoundation.h>
#import <AudioToolbox/AudioToolbox.h>
#import <CoreMedia/CoreMedia.h>
#include <string.h>

#include "voice_capture_darwin.h"

// Two seconds of pending audio bound the memory used while the UI is stalled.
enum { VDBufferBytes = VDMicrophoneSampleRate * sizeof(int16_t) * 2 };

@interface VDMicrophone : NSObject <AVCaptureAudioDataOutputSampleBufferDelegate> {
    unsigned char pending[VDBufferBytes];
    size_t pendingBytes;
}
@property (retain) AVCaptureSession *session;
@property (retain) AVCaptureDevice *device;
@property (retain) AVCaptureAudioDataOutput *output;
@property (assign) dispatch_queue_t queue;
@end

@implementation VDMicrophone
- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)sample fromConnection:(AVCaptureConnection *)connection {
    CMFormatDescriptionRef description = CMSampleBufferGetFormatDescription(sample);
    const AudioStreamBasicDescription *format = description ? CMAudioFormatDescriptionGetStreamBasicDescription(description) : NULL;
    CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sample);
    if (!block || !format || format->mFormatID != kAudioFormatLinearPCM || format->mSampleRate != VDMicrophoneSampleRate ||
        format->mChannelsPerFrame != 1 || format->mBitsPerChannel != 16 || format->mBytesPerFrame != sizeof(int16_t) ||
        !(format->mFormatFlags & kLinearPCMFormatFlagIsSignedInteger) || (format->mFormatFlags & kLinearPCMFormatFlagIsBigEndian)) {
        return;
    }
    size_t length = CMBlockBufferGetDataLength(block);
    if (length % sizeof(int16_t) != 0 || length > VDBufferBytes) return;
    @synchronized (self) {
        if (pendingBytes + length > VDBufferBytes) {
            size_t excess = pendingBytes + length - VDBufferBytes;
            pendingBytes -= excess;
            memmove(pending, pending + excess, pendingBytes);
        }
        if (CMBlockBufferCopyDataBytes(block, 0, length, pending + pendingBytes) == noErr) pendingBytes += length;
    }
}

- (size_t)read:(void *)target capacity:(size_t)capacity {
    @synchronized (self) {
        size_t length = MIN(pendingBytes, capacity);
        memcpy(target, pending, length);
        pendingBytes -= length;
        memmove(pending, pending + length, pendingBytes);
        return length;
    }
}

- (void)dealloc {
    [_session release];
    [_device release];
    [_output release];
    if (_queue) dispatch_release(_queue);
    [super dealloc];
}
@end

char *videronMicrophoneDevices(void) {
    @autoreleasepool {
        NSMutableArray *devices = [NSMutableArray array];
        // This enumerates external and built-in microphones on all supported macOS versions.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        for (AVCaptureDevice *device in [AVCaptureDevice devicesWithMediaType:AVMediaTypeAudio]) {
#pragma clang diagnostic pop
            if (device.connected) [devices addObject:@{ @"id": device.uniqueID, @"label": device.localizedName }];
        }
        NSData *json = [NSJSONSerialization dataWithJSONObject:devices options:0 error:NULL];
        return json ? strdup([[[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] autorelease].UTF8String) : NULL;
    }
}

int videronMicrophoneAuthorize(void) {
    @autoreleasepool {
        if (@available(macOS 10.14, *)) {
            AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
            if (status != AVAuthorizationStatusNotDetermined) return status == AVAuthorizationStatusAuthorized;
            dispatch_semaphore_t permission = dispatch_semaphore_create(0);
            __block BOOL granted = NO;
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL allowed) {
                granted = allowed;
                dispatch_semaphore_signal(permission);
            }];
            dispatch_semaphore_wait(permission, DISPATCH_TIME_FOREVER);
            dispatch_release(permission);
            return granted;
        }
        return YES;
    }
}

void *videronMicrophoneStart(const char *preferred, char **label, int *status) {
    @autoreleasepool {
        *status = VDMicrophoneFailed;
        // Check without prompting. The user-facing request runs separately so
        // cancelling that prompt cannot start a new capture session later.
        if (@available(macOS 10.14, *)) {
            if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusAuthorized) {
                *status = VDMicrophoneDenied;
                return NULL;
            }
        }
        AVCaptureDevice *device = *preferred ? [AVCaptureDevice deviceWithUniqueID:[NSString stringWithUTF8String:preferred]] : nil;
        if (!device.connected || ![device hasMediaType:AVMediaTypeAudio]) device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeAudio];
        if (!device.connected) {
            *status = VDMicrophoneMissing;
            return NULL;
        }
        AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:NULL];
        AVCaptureSession *session = [[[AVCaptureSession alloc] init] autorelease];
        AVCaptureAudioDataOutput *output = [[[AVCaptureAudioDataOutput alloc] init] autorelease];
        if (!input || ![session canAddInput:input]) return NULL;
        [session addInput:input];
        if (![session canAddOutput:output]) return NULL;
        output.audioSettings = @{
            AVFormatIDKey: @(kAudioFormatLinearPCM), AVSampleRateKey: @(VDMicrophoneSampleRate), AVNumberOfChannelsKey: @1,
            AVLinearPCMBitDepthKey: @16, AVLinearPCMIsFloatKey: @NO, AVLinearPCMIsBigEndianKey: @NO,
            AVLinearPCMIsNonInterleaved: @NO
        };
        [session addOutput:output];
        VDMicrophone *recorder = [[VDMicrophone alloc] init];
        recorder.session = session;
        recorder.device = device;
        recorder.output = output;
        recorder.queue = dispatch_queue_create("com.videron.microphone", DISPATCH_QUEUE_SERIAL);
        [output setSampleBufferDelegate:recorder queue:recorder.queue];
        [session startRunning];
        if (!session.running) {
            videronMicrophoneStop(recorder);
            return NULL;
        }
        const char *name = device.localizedName.UTF8String;
        *label = strdup(name ? name : "");
        return recorder;
    }
}

size_t videronMicrophoneRead(void *handle, void *target, size_t capacity, int *ended) {
    @autoreleasepool {
        VDMicrophone *recorder = handle;
        *ended = !recorder.session.running || !recorder.device.connected;
        return [recorder read:target capacity:capacity];
    }
}

void videronMicrophoneStop(void *handle) {
    videronMicrophoneFinish(handle, NULL, 0);
}

size_t videronMicrophoneFinish(void *handle, void *target, size_t capacity) {
    @autoreleasepool {
        VDMicrophone *recorder = handle;
        [recorder.session stopRunning];
        [recorder.output setSampleBufferDelegate:nil queue:NULL];
        dispatch_sync(recorder.queue, ^{});
        size_t length = target ? [recorder read:target capacity:capacity] : 0;
        [recorder release];
        return length;
    }
}
