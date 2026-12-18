// SPDX-License-Identifier: GPL-3.0-or-later

// JNI shim C++ para conectar Kotlin -> Rust
// As funções Rust são exportadas com nomes Java_com_zold_iosarm_IkernelNative_*
// Este arquivo apenas garante linkagem correta

#include <jni.h>
#include <android/log.h>

#define LOG_TAG "IkernelJNI"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, LOG_TAG, __VA_ARGS__)

// Declarações das funções Rust (exportadas do cdylib)
extern "C" {
    jlong Java_com_zold_iosarm_IkernelNative_createRuntime(JNIEnv*, jclass);
    void Java_com_zold_iosarm_IkernelNative_destroyRuntime(JNIEnv*, jclass, jlong);
    jlong Java_com_zold_iosarm_IkernelNative_loadMachO(JNIEnv*, jclass, jlong, jbyteArray);
    jint Java_com_zold_iosarm_IkernelNative_setupGuest(JNIEnv*, jclass, jlong, jlong, jlong, jlong);
    jint Java_com_zold_iosarm_IkernelNative_initRuntime(JNIEnv*, jclass, jlong);
    jint Java_com_zold_iosarm_IkernelNative_runGuestIteration(JNIEnv*, jclass, jlong);
    jstring Java_com_zold_iosarm_IkernelNative_getLog(JNIEnv*, jclass, jlong);
}

// JNI_OnLoad para registrar nativamente (opcional, as funções já seguem convenção JNI)
extern "C" JNIEXPORT jint JNICALL
JNI_OnLoad(JavaVM* vm, void* reserved) {
    LOGI("JNI_OnLoad: zold_arm_ikernel shim carregado");
    return JNI_VERSION_1_6;
}

extern "C" JNIEXPORT void JNICALL
JNI_OnUnload(JavaVM* vm, void* reserved) {
    LOGI("JNI_OnUnload: zold_arm_ikernel shim descarregado");
}