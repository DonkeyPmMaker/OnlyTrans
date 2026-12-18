#import <Foundation/Foundation.h>
#import <Vision/Vision.h>
#import <ImageIO/ImageIO.h>
#import <CoreGraphics/CoreGraphics.h>
#include <stdlib.h>
#include <string.h>

// Returns a newly allocated UTF-8 JSON string containing an array of OCR blocks:
// [{"id":"...","text":"...","bbox":{"x":...,"y":...,"width":...,"height":...},"confidence":...}]
// Caller must free with onlytrans_free_str().
char *onlytrans_vision_ocr(const char *image_path_cstr) {
    @autoreleasepool {
        if (!image_path_cstr) {
            return strdup("{\"error\":\"null image path\"}");
        }
        NSString *path = [NSString stringWithUTF8String:image_path_cstr];
        NSURL *url = [NSURL fileURLWithPath:path];
        CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
        if (!src) {
            return strdup("{\"error\":\"failed to open image\"}");
        }
        CGImageRef cgImage = CGImageSourceCreateImageAtIndex(src, 0, NULL);
        CFRelease(src);
        if (!cgImage) {
            return strdup("{\"error\":\"failed to decode CGImage\"}");
        }

        size_t imgW = CGImageGetWidth(cgImage);
        size_t imgH = CGImageGetHeight(cgImage);

        VNRecognizeTextRequest *request = [[VNRecognizeTextRequest alloc] init];
        request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        request.usesLanguageCorrection = YES;
        request.recognitionLanguages = @[@"zh-Hans", @"zh-Hant", @"en-US", @"ja-JP", @"ko-KR"];

        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:cgImage options:@{}];
        NSError *error = nil;
        BOOL ok = [handler performRequests:@[request] error:&error];
        CGImageRelease(cgImage);

        if (!ok || error) {
            NSString *msg = error ? error.localizedDescription : @"Vision OCR failed";
            NSDictionary *errDict = @{@"error": msg};
            NSData *data = [NSJSONSerialization dataWithJSONObject:errDict options:0 error:nil];
            NSString *json = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
            return strdup([json UTF8String]);
        }

        NSMutableArray *blocks = [NSMutableArray array];
        NSUInteger idx = 0;
        for (VNRecognizedTextObservation *obs in request.results) {
            VNRecognizedText *top = [[obs topCandidates:1] firstObject];
            if (!top || top.string.length == 0) {
                continue;
            }
            // Vision uses normalized bottom-left coordinates; convert to top-left pixel coordinates.
            CGRect b = obs.boundingBox;
            double x = b.origin.x * (double)imgW;
            double w = b.size.width * (double)imgW;
            double h = b.size.height * (double)imgH;
            double y = (1.0 - b.origin.y - b.size.height) * (double)imgH;

            [blocks addObject:@{
                @"id": [NSString stringWithFormat:@"b%lu", (unsigned long)idx++],
                @"text": top.string,
                @"bbox": @{
                    @"x": @(x),
                    @"y": @(y),
                    @"width": @(w),
                    @"height": @(h)
                },
                @"confidence": @(top.confidence)
            }];
        }

        NSDictionary *result = @{@"blocks": blocks};
        NSData *jsonData = [NSJSONSerialization dataWithJSONObject:result options:0 error:nil];
        NSString *jsonStr = [[NSString alloc] initWithData:jsonData encoding:NSUTF8StringEncoding];
        return strdup([jsonStr UTF8String]);
    }
}

void onlytrans_free_str(char *ptr) {
    if (ptr) {
        free(ptr);
    }
}
