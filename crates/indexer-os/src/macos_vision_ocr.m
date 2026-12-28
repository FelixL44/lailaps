#import <Foundation/Foundation.h>
#import <Vision/Vision.h>
#import <PDFKit/PDFKit.h>
#import <AppKit/AppKit.h>
#import <ImageIO/ImageIO.h>
#import <CoreGraphics/CoreGraphics.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

static char *dup_nsstring_utf8(NSString *str) {
    if (!str) {
        char *empty = (char *)malloc(1);
        if (empty) empty[0] = '\0';
        return empty;
    }
    const char *utf8 = [str UTF8String];
    if (!utf8) {
        char *empty = (char *)malloc(1);
        if (empty) empty[0] = '\0';
        return empty;
    }
    size_t len = strlen(utf8);
    char *copy = (char *)malloc(len + 1);
    if (copy) {
        memcpy(copy, utf8, len + 1);
    }
    return copy;
}

static NSUInteger count_fast_text_boxes(CGImageRef cgImg) {
    if (!cgImg) return 0;
    __block NSUInteger count = 0;
    VNRecognizeTextRequest *req = [[VNRecognizeTextRequest alloc]
        initWithCompletionHandler:^(VNRequest *request, NSError *error) {
            if (!error && request.results) {
                count = request.results.count;
            }
        }];
    req.recognitionLevel = VNRequestTextRecognitionLevelFast;
    req.usesLanguageCorrection = NO;
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:cgImg options:@{}];
    // A failed gate says nothing about text: let the accurate pass decide.
    if (![handler performRequests:@[req] error:nil]) return 1;
    return count;
}

/// `nil` if Vision itself failed; an image without text is `@""`.
static NSString *recognize_accurate_cgimage(CGImageRef cgImg, float *out_mean_conf) {
    if (!cgImg) {
        if (out_mean_conf) *out_mean_conf = 0.0f;
        return @"";
    }
    __block NSMutableArray<NSString *> *lines = [NSMutableArray array];
    __block double total_conf = 0.0;
    __block NSUInteger obs_count = 0;

    VNRecognizeTextRequest *req = [[VNRecognizeTextRequest alloc]
        initWithCompletionHandler:^(VNRequest *request, NSError *error) {
            if (error || !request.results) return;
            for (VNRecognizedTextObservation *obs in request.results) {
                VNRecognizedText *top = [[obs topCandidates:1] firstObject];
                if (top && top.string.length > 0) {
                    [lines addObject:top.string];
                    total_conf += (double)top.confidence;
                    obs_count += 1;
                }
            }
        }];
    req.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
    req.usesLanguageCorrection = YES;
    if (@available(macOS 13.0, *)) {
        req.automaticallyDetectsLanguage = YES;
    }
    req.recognitionLanguages = @[@"de-DE", @"en-US", @"es-ES", @"pt-BR"];

    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:cgImg options:@{}];
    if (![handler performRequests:@[req] error:nil]) return nil;

    if (out_mean_conf) {
        *out_mean_conf = (obs_count > 0) ? (float)(total_conf / (double)obs_count) : 0.0f;
    }
    return [lines componentsJoinedByString:@"\n"];
}

/// Two-tier image OCR: Fast gate (~2–10 ms) skips text-free visual photos immediately;
/// escalates to Accurate multilingual recognition (DE/EN/ES/PT) whenever text is detected.
/// Returns a heap-allocated UTF-8 C string (free via `indexer_macos_free_cstring`), or NULL if the
/// image cannot be decoded or Vision fails.
char *indexer_macos_vision_ocr_image(
    const char *utf8_path,
    int use_fast_gate,
    float *out_confidence
) {
    if (!utf8_path) return NULL;
    @autoreleasepool {
        NSString *nsPath = [NSString stringWithUTF8String:utf8_path];
        if (!nsPath) return NULL;
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
        if (!src) return NULL;

        CGImageRef cgImg = CGImageSourceCreateImageAtIndex(src, 0, NULL);
        CFRelease(src);
        if (!cgImg) return NULL;

        // Vision refuses images under 3 px, which hold no text anyway.
        BOOL tiny = CGImageGetWidth(cgImg) < 3 || CGImageGetHeight(cgImg) < 3;
        if (tiny || (use_fast_gate && count_fast_text_boxes(cgImg) == 0)) {
            CGImageRelease(cgImg);
            if (out_confidence) *out_confidence = 0.0f;
            return dup_nsstring_utf8(@"");
        }

        float conf = 0.0f;
        NSString *text = recognize_accurate_cgimage(cgImg, &conf);
        CGImageRelease(cgImg);
        if (!text) return NULL;
        if (out_confidence) *out_confidence = conf;
        return dup_nsstring_utf8(text);
    }
}

/// Renders a specific 1-based PDF page via PDFKit at 1600px max dimension and runs Accurate Apple Vision OCR.
char *indexer_macos_vision_ocr_pdf_page(
    const char *utf8_path,
    uint32_t page_number_1based,
    float *out_confidence
) {
    if (!utf8_path || page_number_1based == 0) return NULL;
    @autoreleasepool {
        NSString *nsPath = [NSString stringWithUTF8String:utf8_path];
        if (!nsPath) return NULL;
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        PDFDocument *doc = [[PDFDocument alloc] initWithURL:url];
        if (!doc || doc.isLocked) return NULL; // locked: a password is needed to see the pages

        NSUInteger idx = (NSUInteger)(page_number_1based - 1);
        if (idx >= doc.pageCount) {
            if (out_confidence) *out_confidence = 0.0f;
            return dup_nsstring_utf8(@"");
        }

        PDFPage *page = [doc pageAtIndex:idx];
        if (!page) return NULL;

        NSImage *thumb = [page thumbnailOfSize:NSMakeSize(1600.0, 1600.0)
                                        forBox:kPDFDisplayBoxMediaBox];
        if (!thumb) return NULL;

        CGImageRef cgImg = [thumb CGImageForProposedRect:NULL context:nil hints:nil];
        if (!cgImg) return NULL;

        float conf = 0.0f;
        NSString *text = recognize_accurate_cgimage(cgImg, &conf);
        if (!text) return NULL;
        if (out_confidence) *out_confidence = conf;
        return dup_nsstring_utf8(text);
    }
}

void indexer_macos_free_cstring(char *ptr) {
    if (ptr) {
        free(ptr);
    }
}

/// Decodes any ImageIO-readable image (incl. HEIC/HEIF), applies the EXIF orientation and
/// stretches it to `size`×`size` RGB (row-major, 3 bytes/px) into `out_rgb`. Returns 0 on success.
int indexer_macos_decode_rgb_square(const char *utf8_path, uint32_t size, uint8_t *out_rgb) {
    if (!utf8_path || !out_rgb || size == 0) return -1;
    @autoreleasepool {
        NSString *nsPath = [NSString stringWithUTF8String:utf8_path];
        if (!nsPath) return -1;
        CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:nsPath], NULL);
        if (!src) return -1;
        NSDictionary *opts = @{
            (__bridge id)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (__bridge id)kCGImageSourceCreateThumbnailWithTransform: @YES,
            (__bridge id)kCGImageSourceThumbnailMaxPixelSize: @(size * 2),
        };
        CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
        CFRelease(src);
        if (!img) return -1;

        uint8_t *rgba = (uint8_t *)calloc((size_t)size * size * 4, 1);
        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        CGContextRef ctx = CGBitmapContextCreate(rgba, size, size, 8, (size_t)size * 4, cs,
                                                 kCGImageAlphaNoneSkipLast | kCGBitmapByteOrder32Big);
        CGColorSpaceRelease(cs);
        if (!ctx || !rgba) {
            if (ctx) CGContextRelease(ctx);
            free(rgba);
            CGImageRelease(img);
            return -1;
        }
        CGContextSetInterpolationQuality(ctx, kCGInterpolationHigh);
        CGContextDrawImage(ctx, CGRectMake(0, 0, size, size), img);
        CGContextRelease(ctx);
        CGImageRelease(img);
        for (size_t i = 0; i < (size_t)size * size; i++) {
            out_rgb[i * 3 + 0] = rgba[i * 4 + 0];
            out_rgb[i * 3 + 1] = rgba[i * 4 + 1];
            out_rgb[i * 3 + 2] = rgba[i * 4 + 2];
        }
        free(rgba);
        return 0;
    }
}
