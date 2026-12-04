// Copyright 2025 Divy Srivastava. All rights reserved. MIT license.

#include <android/log.h>
#include <android/looper.h>
#include <fcntl.h>
#include <jni.h>
#include <unistd.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <functional>
#include <map>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "init_script.h"
#include "laufey_json.h"
#include "runtime_loader.h"

namespace {

constexpr const char* kTag = "laufey";

JavaVM* g_vm = nullptr;
jclass g_host = nullptr;
jobject g_context = nullptr;

struct HostMethods {
  jmethodID create_window;
  jmethodID close_window;
  jmethodID show_window;
  jmethodID hide_window;
  jmethodID focus_window;
  jmethodID navigate;
  jmethodID evaluate;
  jmethodID set_title;
  jmethodID quit;
  jmethodID open_external;
} g_methods;

JNIEnv* UiEnv() {
  JNIEnv* env = nullptr;
  g_vm->GetEnv(reinterpret_cast<void**>(&env), JNI_VERSION_1_6);
  return env;
}

jstring ToJava(JNIEnv* env, const std::string& utf8) {
  std::u16string utf16;
  utf16.reserve(utf8.size());
  size_t i = 0;
  while (i < utf8.size()) {
    unsigned char c = static_cast<unsigned char>(utf8[i]);
    uint32_t cp = 0xFFFD;
    size_t len = 1;
    if (c < 0x80) {
      cp = c;
    } else if ((c >> 5) == 0x6 && i + 1 < utf8.size()) {
      cp = ((c & 0x1F) << 6) | (utf8[i + 1] & 0x3F);
      len = 2;
    } else if ((c >> 4) == 0xE && i + 2 < utf8.size()) {
      cp = ((c & 0x0F) << 12) | ((utf8[i + 1] & 0x3F) << 6) |
           (utf8[i + 2] & 0x3F);
      len = 3;
    } else if ((c >> 3) == 0x1E && i + 3 < utf8.size()) {
      cp = ((c & 0x07) << 18) | ((utf8[i + 1] & 0x3F) << 12) |
           ((utf8[i + 2] & 0x3F) << 6) | (utf8[i + 3] & 0x3F);
      len = 4;
    }
    i += len;
    if (cp >= 0x10000) {
      cp -= 0x10000;
      utf16.push_back(static_cast<char16_t>(0xD800 + (cp >> 10)));
      utf16.push_back(static_cast<char16_t>(0xDC00 + (cp & 0x3FF)));
    } else {
      utf16.push_back(static_cast<char16_t>(cp));
    }
  }
  return env->NewString(reinterpret_cast<const jchar*>(utf16.data()),
                        static_cast<jsize>(utf16.size()));
}

std::string FromJava(JNIEnv* env, jstring value) {
  std::string out;
  if (value == nullptr) {
    return out;
  }
  jsize len = env->GetStringLength(value);
  const jchar* chars = env->GetStringChars(value, nullptr);
  for (jsize i = 0; i < len; ++i) {
    uint32_t cp = chars[i];
    if (cp >= 0xD800 && cp <= 0xDBFF && i + 1 < len && chars[i + 1] >= 0xDC00 &&
        chars[i + 1] <= 0xDFFF) {
      cp = 0x10000 + ((cp - 0xD800) << 10) + (chars[i + 1] - 0xDC00);
      ++i;
    }
    if (cp < 0x80) {
      out.push_back(static_cast<char>(cp));
    } else if (cp < 0x800) {
      out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
      out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    } else if (cp < 0x10000) {
      out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
      out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
      out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    } else {
      out.push_back(static_cast<char>(0xF0 | (cp >> 18)));
      out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
      out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
      out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    }
  }
  env->ReleaseStringChars(value, chars);
  return out;
}

void CheckException(JNIEnv* env) {
  if (env->ExceptionCheck()) {
    env->ExceptionDescribe();
    env->ExceptionClear();
  }
}

class UiQueue {
 public:
  bool Init() {
    looper_ = ALooper_forThread();
    if (looper_ == nullptr || pipe2(fds_, O_CLOEXEC | O_NONBLOCK) != 0) {
      return false;
    }
    ALooper_acquire(looper_);
    return ALooper_addFd(looper_, fds_[0], ALOOPER_POLL_CALLBACK,
                         ALOOPER_EVENT_INPUT, &UiQueue::OnReadable, this) == 1;
  }

  void Post(std::function<void()> task) {
    {
      std::lock_guard<std::mutex> lock(mutex_);
      tasks_.push_back(std::move(task));
    }
    char byte = 1;
    ssize_t written = write(fds_[1], &byte, 1);
    (void)written;
  }

 private:
  static int OnReadable(int fd, int, void* data) {
    char buf[64];
    while (read(fd, buf, sizeof(buf)) > 0) {
    }
    auto* self = static_cast<UiQueue*>(data);
    std::deque<std::function<void()>> tasks;
    {
      std::lock_guard<std::mutex> lock(self->mutex_);
      tasks.swap(self->tasks_);
    }
    JNIEnv* env = UiEnv();
    for (auto& task : tasks) {
      env->PushLocalFrame(16);
      task();
      CheckException(env);
      env->PopLocalFrame(nullptr);
    }
    return 1;
  }

  ALooper* looper_ = nullptr;
  int fds_[2] = {-1, -1};
  std::mutex mutex_;
  std::deque<std::function<void()>> tasks_;
};

UiQueue g_ui;

void RedirectStdioToLogcat() {
  int fds[2];
  if (pipe(fds) != 0) {
    return;
  }
  setvbuf(stdout, nullptr, _IOLBF, 0);
  setvbuf(stderr, nullptr, _IONBF, 0);
  dup2(fds[1], STDOUT_FILENO);
  dup2(fds[1], STDERR_FILENO);
  close(fds[1]);
  std::thread([fd = fds[0]] {
    std::string line;
    char buf[1024];
    ssize_t n;
    while ((n = read(fd, buf, sizeof(buf))) > 0) {
      for (ssize_t i = 0; i < n; ++i) {
        if (buf[i] == '\n') {
          __android_log_write(ANDROID_LOG_INFO, "laufey-runtime", line.c_str());
          line.clear();
        } else {
          line.push_back(buf[i]);
        }
      }
    }
  }).detach();
}

struct WindowState {
  int width = 0;
  int height = 0;
  bool visible = false;
};

struct JsResultCall {
  laufey_js_result_fn callback;
  void* data;
};

class AndroidWebViewBackend : public LaufeyBackend {
 public:
  void CreateWindow(uint32_t window_id, int width, int height) override {
    CreateWindowEx(window_id, width, height, 0);
  }

  void CreateWindowEx(uint32_t window_id, int, int, uint32_t flags) override {
    {
      std::lock_guard<std::mutex> lock(mutex_);
      windows_[window_id] = WindowState{};
    }
    std::string script =
        BuildInitScript(RuntimeLoader::GetInstance()->GetJsNamespace(),
                        "__laufeyHost.postMessage(JSON.stringify({\n"
                        "            callId: callId,\n"
                        "            method: path.join('.'),\n"
                        "            args: processedArgs\n"
                        "          }));");
    bool show = (flags & LAUFEY_WINDOW_FLAG_HIDDEN) == 0;
    g_ui.Post([window_id, script, show] {
      JNIEnv* env = UiEnv();
      env->CallStaticVoidMethod(g_host, g_methods.create_window,
                                static_cast<jint>(window_id),
                                ToJava(env, script));
      if (show) {
        CheckException(env);
        env->CallStaticVoidMethod(g_host, g_methods.show_window,
                                  static_cast<jint>(window_id));
      }
    });
  }

  void CloseWindow(uint32_t window_id) override {
    CallWindow(g_methods.close_window, window_id);
  }

  void Navigate(uint32_t window_id, const std::string& url) override {
    g_ui.Post([window_id, url] {
      JNIEnv* env = UiEnv();
      env->CallStaticVoidMethod(g_host, g_methods.navigate,
                                static_cast<jint>(window_id), ToJava(env, url));
    });
  }

  void SetTitle(uint32_t window_id, const std::string& title) override {
    g_ui.Post([window_id, title] {
      JNIEnv* env = UiEnv();
      env->CallStaticVoidMethod(g_host, g_methods.set_title,
                                static_cast<jint>(window_id),
                                ToJava(env, title));
    });
  }

  void ExecuteJs(uint32_t window_id, const std::string& script,
                 laufey_js_result_fn callback, void* callback_data) override {
    jlong token = 0;
    if (callback != nullptr) {
      token =
          reinterpret_cast<jlong>(new JsResultCall{callback, callback_data});
    }
    Evaluate(window_id, script, token);
  }

  void SetWindowSize(uint32_t, int, int) override {}

  void GetWindowSize(uint32_t window_id, int* width, int* height) override {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = windows_.find(window_id);
    if (width != nullptr) {
      *width = it == windows_.end() ? 0 : it->second.width;
    }
    if (height != nullptr) {
      *height = it == windows_.end() ? 0 : it->second.height;
    }
  }

  void SetWindowPosition(uint32_t, int, int) override {}

  void GetWindowPosition(uint32_t, int* x, int* y) override {
    if (x != nullptr) {
      *x = 0;
    }
    if (y != nullptr) {
      *y = 0;
    }
  }

  void SetResizable(uint32_t, bool) override {}

  bool IsResizable(uint32_t) override {
    return true;
  }

  void SetAlwaysOnTop(uint32_t, bool) override {}

  bool IsAlwaysOnTop(uint32_t) override {
    return false;
  }

  bool IsVisible(uint32_t window_id) override {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = windows_.find(window_id);
    return it != windows_.end() && it->second.visible;
  }

  void Show(uint32_t window_id) override {
    CallWindow(g_methods.show_window, window_id);
  }

  void Hide(uint32_t window_id) override {
    CallWindow(g_methods.hide_window, window_id);
  }

  void Focus(uint32_t window_id) override {
    CallWindow(g_methods.focus_window, window_id);
  }

  void Quit() override {
    if (quitting_.exchange(true)) {
      return;
    }
    g_ui.Post([] { UiEnv()->CallStaticVoidMethod(g_host, g_methods.quit); });
    std::thread([] {
      std::thread([] {
        std::this_thread::sleep_for(std::chrono::seconds(5));
        _exit(0);
      }).detach();
      RuntimeLoader::GetInstance()->Shutdown();
      fflush(stdout);
      std::this_thread::sleep_for(std::chrono::milliseconds(300));
      _exit(0);
    }).detach();
  }

  void PostUiTask(void (*task)(void*), void* data) override {
    g_ui.Post([task, data] { task(data); });
  }

  void Run() override {}

  void InvokeJsCallback(uint32_t window_id, uint64_t callback_id,
                        laufey::ValuePtr args) override {
    Evaluate(window_id,
             BuildInvokeCallbackScript(callback_id, json::Serialize(args)), 0);
  }

  void ReleaseJsCallback(uint32_t window_id, uint64_t callback_id) override {
    Evaluate(window_id, BuildReleaseCallbackScript(callback_id), 0);
  }

  void RespondToJsCall(uint32_t window_id, uint64_t call_id,
                       laufey::ValuePtr result,
                       laufey::ValuePtr error) override {
    std::string result_json = json::Serialize(result);
    std::string error_json = error ? json::Serialize(error) : "null";
    Evaluate(window_id,
             BuildRespondScript(call_id, result_json, error_json,
                                static_cast<bool>(error)),
             0);
  }

  void SetApplicationMenu(uint32_t, laufey_value_t* menu_template,
                          const laufey_backend_api_t* api, laufey_menu_click_fn,
                          void*) override {
    if (menu_template != nullptr) {
      api->value_free(menu_template);
    }
  }

  void ShowContextMenu(uint32_t, int, int, laufey_value_t* menu_template,
                       const laufey_backend_api_t* api, laufey_menu_click_fn,
                       void*) override {
    if (menu_template != nullptr) {
      api->value_free(menu_template);
    }
  }

  void OpenDevTools(uint32_t) override {}

  void OpenExternalURL(const std::string& url) override {
    g_ui.Post([url] {
      JNIEnv* env = UiEnv();
      env->CallStaticVoidMethod(g_host, g_methods.open_external,
                                ToJava(env, url));
    });
  }

  int ShowDialog(uint32_t, int, const std::string&, const std::string&,
                 const std::string&, char** out_input_value) override {
    if (out_input_value != nullptr) {
      *out_input_value = nullptr;
    }
    return 0;
  }

  void* GetPlatformHandle(int kind) override {
    switch (kind) {
      case LAUFEY_PLATFORM_HANDLE_JAVA_VM:
        return g_vm;
      case LAUFEY_PLATFORM_HANDLE_ANDROID_CONTEXT:
        return g_context;
      default:
        return nullptr;
    }
  }

  void OnSize(uint32_t window_id, int width, int height) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = windows_.find(window_id);
    if (it != windows_.end()) {
      it->second.width = width;
      it->second.height = height;
    }
  }

  void OnVisibility(uint32_t window_id, bool visible) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = windows_.find(window_id);
    if (it != windows_.end()) {
      it->second.visible = visible;
    }
  }

  void OnWindowClosed(uint32_t window_id) {
    bool last = false;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      last = windows_.erase(window_id) > 0 && windows_.empty();
    }
    if (last && RuntimeLoader::GetInstance()->QuitOnLastWindowClosed()) {
      Quit();
    }
  }

 private:
  void CallWindow(jmethodID method, uint32_t window_id) {
    g_ui.Post([method, window_id] {
      UiEnv()->CallStaticVoidMethod(g_host, method,
                                    static_cast<jint>(window_id));
    });
  }

  void Evaluate(uint32_t window_id, const std::string& script, jlong token) {
    g_ui.Post([window_id, script, token] {
      JNIEnv* env = UiEnv();
      env->CallStaticVoidMethod(g_host, g_methods.evaluate,
                                static_cast<jint>(window_id),
                                ToJava(env, script), token);
    });
  }

  std::mutex mutex_;
  std::map<uint32_t, WindowState> windows_;
  std::atomic<bool> quitting_{false};
};

AndroidWebViewBackend* g_backend = nullptr;

jboolean NativeStart(JNIEnv* env, jclass, jobject context, jstring runtime,
                     jobjectArray vars) {
  g_context = env->NewGlobalRef(context);
  jsize count = vars == nullptr ? 0 : env->GetArrayLength(vars);
  for (jsize i = 0; i < count; ++i) {
    auto entry = static_cast<jstring>(env->GetObjectArrayElement(vars, i));
    std::string pair = FromJava(env, entry);
    env->DeleteLocalRef(entry);
    size_t eq = pair.find('=');
    if (eq != std::string::npos) {
      setenv(pair.substr(0, eq).c_str(), pair.substr(eq + 1).c_str(), 1);
    }
  }
  RedirectStdioToLogcat();
  if (!g_ui.Init()) {
    __android_log_write(ANDROID_LOG_ERROR, kTag,
                        "cannot attach to main looper");
    return JNI_FALSE;
  }
  g_backend = new AndroidWebViewBackend();
  RuntimeLoader* loader = RuntimeLoader::GetInstance();
  loader->SetBackend(g_backend);
  std::string path = FromJava(env, runtime);
  if (!loader->Load(path) || !loader->Start()) {
    __android_log_print(ANDROID_LOG_ERROR, kTag, "cannot start runtime %s",
                        path.c_str());
    return JNI_FALSE;
  }
  return JNI_TRUE;
}

void NativeOnMessage(JNIEnv* env, jclass, jint window, jstring json_message) {
  laufey::ValuePtr msg = json::ParseJson(FromJava(env, json_message));
  if (!msg || !msg->IsDict()) {
    return;
  }
  const auto& dict = msg->GetDict();
  auto call_id_it = dict.find("callId");
  auto method_it = dict.find("method");
  auto args_it = dict.find("args");
  if (call_id_it == dict.end() || method_it == dict.end()) {
    return;
  }
  uint64_t call_id = 0;
  if (call_id_it->second->IsInt()) {
    call_id = static_cast<uint64_t>(call_id_it->second->GetInt());
  } else if (call_id_it->second->IsDouble()) {
    call_id = static_cast<uint64_t>(call_id_it->second->GetDouble());
  }
  std::string method =
      method_it->second->IsString() ? method_it->second->GetString() : "";
  laufey::ValuePtr args =
      args_it != dict.end() ? args_it->second : laufey::Value::List();
  RuntimeLoader::GetInstance()->OnJsCall(static_cast<uint32_t>(window), call_id,
                                         method, args);
}

void NativeOnPageLoad(JNIEnv*, jclass, jint window) {
  RuntimeLoader::GetInstance()->DispatchPageLoadEvent(
      static_cast<uint32_t>(window));
}

void NativeOnSize(JNIEnv*, jclass, jint window, jint width, jint height) {
  if (g_backend != nullptr) {
    g_backend->OnSize(static_cast<uint32_t>(window), width, height);
  }
}

void NativeOnVisibility(JNIEnv*, jclass, jint window, jboolean visible) {
  if (g_backend != nullptr) {
    g_backend->OnVisibility(static_cast<uint32_t>(window), visible);
  }
}

jboolean NativeOnBack(JNIEnv*, jclass, jint window) {
  return RuntimeLoader::GetInstance()->DispatchCloseRequestedEvent(
             static_cast<uint32_t>(window))
             ? JNI_TRUE
             : JNI_FALSE;
}

void NativeOnWindowClosed(JNIEnv*, jclass, jint window) {
  if (g_backend != nullptr) {
    g_backend->OnWindowClosed(static_cast<uint32_t>(window));
  }
}

void NativeJsResult(JNIEnv* env, jclass, jlong token, jstring json_result) {
  auto* call = reinterpret_cast<JsResultCall*>(token);
  if (call == nullptr) {
    return;
  }
  if (json_result == nullptr) {
    call->callback(nullptr, nullptr, call->data);
  } else {
    laufey_value value(json::ParseJson(FromJava(env, json_result)));
    call->callback(&value, nullptr, call->data);
  }
  delete call;
}

const JNINativeMethod kNatives[] = {
    {"nativeStart",
     "(Landroid/content/Context;Ljava/lang/String;[Ljava/lang/String;)Z",
     reinterpret_cast<void*>(NativeStart)},
    {"nativeOnMessage", "(ILjava/lang/String;)V",
     reinterpret_cast<void*>(NativeOnMessage)},
    {"nativeOnPageLoad", "(I)V", reinterpret_cast<void*>(NativeOnPageLoad)},
    {"nativeOnSize", "(III)V", reinterpret_cast<void*>(NativeOnSize)},
    {"nativeOnVisibility", "(IZ)V",
     reinterpret_cast<void*>(NativeOnVisibility)},
    {"nativeOnBack", "(I)Z", reinterpret_cast<void*>(NativeOnBack)},
    {"nativeOnWindowClosed", "(I)V",
     reinterpret_cast<void*>(NativeOnWindowClosed)},
    {"nativeJsResult", "(JLjava/lang/String;)V",
     reinterpret_cast<void*>(NativeJsResult)},
};

bool LookupMethods(JNIEnv* env) {
  struct {
    jmethodID* slot;
    const char* name;
    const char* signature;
  } entries[] = {
      {&g_methods.create_window, "createWindow", "(ILjava/lang/String;)V"},
      {&g_methods.close_window, "closeWindow", "(I)V"},
      {&g_methods.show_window, "showWindow", "(I)V"},
      {&g_methods.hide_window, "hideWindow", "(I)V"},
      {&g_methods.focus_window, "focusWindow", "(I)V"},
      {&g_methods.navigate, "navigate", "(ILjava/lang/String;)V"},
      {&g_methods.evaluate, "evaluate", "(ILjava/lang/String;J)V"},
      {&g_methods.set_title, "setTitle", "(ILjava/lang/String;)V"},
      {&g_methods.quit, "quit", "()V"},
      {&g_methods.open_external, "openExternal", "(Ljava/lang/String;)V"},
  };
  for (auto& entry : entries) {
    *entry.slot = env->GetStaticMethodID(g_host, entry.name, entry.signature);
    if (*entry.slot == nullptr) {
      __android_log_print(ANDROID_LOG_ERROR, kTag, "missing LaufeyHost.%s",
                          entry.name);
      return false;
    }
  }
  return true;
}

}  // namespace

extern "C" JNIEXPORT jint JNI_OnLoad(JavaVM* vm, void*) {
  g_vm = vm;
  JNIEnv* env = nullptr;
  if (vm->GetEnv(reinterpret_cast<void**>(&env), JNI_VERSION_1_6) != JNI_OK) {
    return JNI_ERR;
  }
  jclass host = env->FindClass("dev/laufey/android/LaufeyHost");
  if (host == nullptr) {
    return JNI_ERR;
  }
  g_host = static_cast<jclass>(env->NewGlobalRef(host));
  env->DeleteLocalRef(host);
  if (env->RegisterNatives(g_host, kNatives,
                           sizeof(kNatives) / sizeof(kNatives[0])) != JNI_OK ||
      !LookupMethods(env)) {
    return JNI_ERR;
  }
  return JNI_VERSION_1_6;
}

LaufeyBackend* CreateLaufeyBackend() {
  return new AndroidWebViewBackend();
}
