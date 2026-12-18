# SPDX-License-Identifier: GPL-3.0-or-later

# CMakeLists.txt para zold-ios-arm
# Inclui a biblioteca nativa zold_arm_ikernel compilada via cargo

cmake_minimum_required(VERSION 3.18.1)

project("zold-ios-arm" LANGUAGES C CXX)

# Caminho para a biblioteca Rust pré-compilada
# Espera-se que libzold_arm_ikernel.so esteja em ../../zold-arm-ikernel/target/aarch64-linux-android/release/
set(RUST_LIB_DIR "${CMAKE_SOURCE_DIR}/../../zold-arm-ikernel/target/aarch64-linux-android/release")

# Verificar se a biblioteca existe
if(EXISTS "${RUST_LIB_DIR}/libzold_arm_ikernel.so")
    message(STATUS "Encontrada biblioteca Rust: ${RUST_LIB_DIR}/libzold_arm_ikernel.so")
    
    # Criar target de biblioteca importada
    add_library(zold_arm_ikernel SHARED IMPORTED)
    set_target_properties(zold_arm_ikernel PROPERTIES
        IMPORTED_LOCATION "${RUST_LIB_DIR}/libzold_arm_ikernel.so"
    )
    
    # Criar wrapper JNI nativo (pequeno shim C++)
    add_library(ikernel_jni SHARED
        src/main/cpp/ikernel_jni.cpp
    )
    target_link_libraries(ikernel_jni zold_arm_ikernel log)
    
    # Linkar com o app
    target_link_libraries(${PROJECT_NAME} ikernel_jni)
else()
    message(WARNING "Biblioteca Rust nao encontrada em ${RUST_LIB_DIR}/libzold_arm_ikernel.so")
    message(WARNING "Execute: cd ../../zold-arm-ikernel && cargo build --target aarch64-linux-android --release")
endif()