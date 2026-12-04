// Copyright 2025 Divy Srivastava. All rights reserved. MIT license.

#include <android/log.h>
#include <jni.h>

#include "laufey.h"

namespace {

jint ApiVersion(JNIEnv*, jclass) {
  return LAUFEY_API_VERSION;
}

const JNINativeMethod kLaufeyMethods[] = {
    {"apiVersion", "()I", reinterpret_cast<void*>(ApiVersion)},
};

}  // namespace

extern "C" JNIEXPORT jint JNI_OnLoad(JavaVM* vm, void*) {
  JNIEnv* env = nullptr;
  if (vm->GetEnv(reinterpret_cast<void**>(&env), JNI_VERSION_1_6) != JNI_OK) {
    return JNI_ERR;
  }
  jclass laufey = env->FindClass("dev/laufey/android/Laufey");
  if (laufey == nullptr ||
      env->RegisterNatives(
          laufey, kLaufeyMethods,
          sizeof(kLaufeyMethods) / sizeof(kLaufeyMethods[0])) != JNI_OK) {
    return JNI_ERR;
  }
  __android_log_print(ANDROID_LOG_INFO, "laufey", "JNI_OnLoad api %d",
                      LAUFEY_API_VERSION);
  return JNI_VERSION_1_6;
}
