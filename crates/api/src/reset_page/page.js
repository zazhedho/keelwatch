const token = new URLSearchParams(window.location.search).get("token");
window.history.replaceState(null, "", window.location.pathname);

const stylesheet = document.createElement("link");
stylesheet.rel = "stylesheet";
stylesheet.href = "/reset-password/page.css";
document.head.append(stylesheet);

const translations = {
  en: {
    title: "Reset password",
    intro: "Create a new password for your Keelwatch account.",
    language: "Language",
    password: "New password",
    confirmation: "Confirm password",
    hints: [
      "Use 8–64 characters.",
      "Include at least one lowercase letter (a–z), one uppercase letter (A–Z), one digit (0–9), and one symbol.",
      "Avoid your full name, any part of your name with at least 3 characters, and the part of your email before @ if it has at least 3 characters.",
      "Avoid three letters or digits in ascending or descending order and three identical digits in a row.",
      "Use a password different from your current one.",
    ],
    show: "Show passwords",
    hide: "Hide passwords",
    save: "Save new password",
    saving: "Saving…",
    pending: "Saving your new password…",
    expired: "This link has expired. Request a new link through Forgot password.",
    retry: "Could not save your password. Try again.",
    mismatch: "The passwords do not match.",
    invalid: "Your new password does not meet the requirements.",
    success: "Password saved. You can sign in now.",
    signIn: "Sign in",
    resultLabel: "Password reset status",
    reasons: {
      required: "Enter a new password.",
      different: "Choose a password different from your current one.",
      bytes: "The password is too long. Use fewer special characters or emoji.",
      minimum: "Use at least 8 characters.",
      maximum: "Use at most 64 characters.",
      lowercase: "Include at least one lowercase letter (a–z).",
      uppercase: "Include at least one uppercase letter (A–Z).",
      number: "Include at least one digit (0–9).",
      symbol: "Include at least one symbol.",
      personal: "Avoid your full name, any part of your name with at least 3 characters, and the part of your email before @ if it has at least 3 characters.",
      sequence: "Avoid three letters or digits in ascending or descending order.",
      repeated: "Avoid three identical digits in a row.",
    },
  },
  id: {
    title: "Atur ulang password",
    intro: "Buat password baru untuk akun Keelwatch kamu.",
    language: "Bahasa",
    password: "Password baru",
    confirmation: "Ulangi password",
    hints: [
      "Gunakan 8–64 karakter.",
      "Tambahkan sedikitnya satu huruf kecil (a–z), satu huruf besar (A–Z), satu angka (0–9), dan satu simbol.",
      "Jangan gunakan nama lengkap, bagian nama yang terdiri dari 3 karakter atau lebih, atau bagian alamat email sebelum @ yang terdiri dari 3 karakter atau lebih.",
      "Hindari tiga huruf atau angka naik atau turun berurutan, serta tiga angka sama berturut-turut.",
      "Password baru harus berbeda dari password saat ini.",
    ],
    show: "Tampilkan password",
    hide: "Sembunyikan password",
    save: "Simpan password baru",
    saving: "Menyimpan…",
    pending: "Sedang menyimpan password baru…",
    expired: "Tautan ini sudah tidak berlaku. Minta tautan baru lewat Lupa password.",
    retry: "Tidak dapat menyimpan password saat ini. Coba lagi.",
    mismatch: "Password yang kamu masukkan belum sama.",
    invalid: "Password baru belum memenuhi ketentuan.",
    success: "Password berhasil disimpan. Silakan masuk.",
    signIn: "Masuk",
    resultLabel: "Status atur ulang password",
    reasons: {
      required: "Password baru wajib diisi.",
      different: "Password baru harus berbeda dari password saat ini.",
      bytes: "Password terlalu panjang. Gunakan lebih sedikit karakter khusus atau emoji.",
      minimum: "Password baru harus memiliki minimal 8 karakter.",
      maximum: "Password baru maksimal 64 karakter.",
      lowercase: "Tambahkan minimal satu huruf kecil (a–z).",
      uppercase: "Tambahkan minimal satu huruf besar (A–Z).",
      number: "Tambahkan minimal satu angka (0–9).",
      symbol: "Tambahkan minimal satu simbol.",
      personal: "Jangan gunakan nama lengkap, bagian nama yang terdiri dari 3 karakter atau lebih, atau bagian alamat email sebelum @ yang terdiri dari 3 karakter atau lebih.",
      sequence: "Hindari tiga huruf atau angka naik atau turun berurutan.",
      repeated: "Jangan gunakan tiga angka sama berturut-turut.",
    },
  },
};

const weakPasswordReasons = [
  ["no longer than 72 bytes", "bytes"],
  ["at least 8 characters", "minimum"],
  ["at most 64 characters", "maximum"],
  ["at least 1 lowercase", "lowercase"],
  ["at least 1 uppercase", "uppercase"],
  ["at least 1 number", "number"],
  ["at least 1 symbol", "symbol"],
  ["personal information", "personal"],
  ["sequential characters", "sequence"],
  ["too many repeated digits", "repeated"],
];

function passwordReason(error) {
  if (error.code === "required") {
    return "required";
  }
  if (error.code === "invalid_format") {
    return "different";
  }
  if (error.code !== "weak_password" || typeof error.message !== "string") {
    return null;
  }
  return weakPasswordReasons.find(([fragment]) => error.message.includes(fragment))?.[1] ?? null;
}

document.addEventListener("DOMContentLoaded", () => {
  const form = document.querySelector("#reset-form");
  const panel = document.querySelector(".panel");
  const brand = document.querySelector(".brand");
  const title = document.querySelector("#page-title");
  const intro = document.querySelector("#page-intro");
  const state = document.querySelector("#state-message");
  const password = document.querySelector("#new-password");
  const confirmation = document.querySelector("#confirm-password");
  const passwordError = document.querySelector("#password-error");
  const confirmationError = document.querySelector("#confirmation-error");
  const toggle = document.querySelector("#toggle-password");
  const submit = document.querySelector("#submit-button");
  const language = document.querySelector("#language");
  const languageLabel = document.querySelector("#language-label");
  const passwordLabel = document.querySelector("#password-label");
  const confirmationLabel = document.querySelector("#confirmation-label");
  const hints = document.querySelectorAll("#password-hint li");
  let text = translations.en;
  let sending = false;
  let stateMessage = null;
  let passwordReasons = [];

  function renderStatus() {
    state.textContent = stateMessage ? text[stateMessage] : "";
    if (stateMessage === "success") {
      const signIn = document.createElement("a");
      signIn.href = "/";
      signIn.textContent = text.signIn;
      state.append(" ", signIn);
    }
    submit.textContent = sending ? text.saving : text.save;
    passwordError.textContent = passwordReasons.map((reason) => text.reasons[reason]).join("\n");
    confirmationError.textContent = confirmation.getAttribute("aria-invalid") === "true"
      ? text.mismatch : "";
    toggle.textContent = toggle.getAttribute("aria-pressed") === "true" ? text.hide : text.show;
    if (stateMessage === "success") {
      panel.setAttribute("aria-label", text.resultLabel);
    }
  }

  function changeLanguage(value) {
    const selected = value === "id" ? "id" : "en";
    text = translations[selected];
    document.documentElement.lang = selected;
    document.title = `${text.title} — Keelwatch`;
    languageLabel.textContent = text.language;
    title.textContent = text.title;
    intro.textContent = text.intro;
    passwordLabel.textContent = text.password;
    confirmationLabel.textContent = text.confirmation;
    hints.forEach((hint, index) => { hint.textContent = text.hints[index]; });
    renderStatus();
  }

  function showExpired() {
    form.hidden = true;
    intro.hidden = true;
    stateMessage = "expired";
    renderStatus();
    state.focus();
  }

  toggle.addEventListener("click", () => {
    const visible = toggle.getAttribute("aria-pressed") !== "true";
    password.type = visible ? "text" : "password";
    confirmation.type = visible ? "text" : "password";
    toggle.setAttribute("aria-pressed", String(visible));
    renderStatus();
  });

  password.addEventListener("input", () => {
    passwordReasons = [];
    password.setAttribute("aria-invalid", "false");
    renderStatus();
  });
  confirmation.addEventListener("input", () => {
    confirmation.setAttribute("aria-invalid", "false");
    renderStatus();
  });
  language.value = "en";
  document.querySelector("#language-control").hidden = false;
  language.addEventListener("change", () => changeLanguage(language.value));

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (sending) {
      return;
    }
    passwordReasons = [];
    password.setAttribute("aria-invalid", "false");
    confirmation.setAttribute("aria-invalid", "false");
    stateMessage = null;

    if (password.value !== confirmation.value) {
      confirmation.setAttribute("aria-invalid", "true");
      renderStatus();
      confirmation.focus();
      return;
    }

    sending = true;
    submit.disabled = true;
    stateMessage = "pending";
    renderStatus();

    try {
      const response = await fetch("/api/auth/password/reset", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ token, password: password.value }),
      });
      const result = await response.json();

      if (response.ok && result?.status === true) {
        form.reset();
        form.remove();
        brand.remove();
        title.remove();
        intro.remove();
        panel.removeAttribute("aria-labelledby");
        state.className = "notice success";
        stateMessage = "success";
        renderStatus();
        state.focus();
        return;
      }

      if (response.status !== 400) {
        stateMessage = "retry";
        return;
      }

      const errors = Array.isArray(result?.error) ? result.error : [];
      if (errors.some((error) => error?.field === "token" && error?.code === "invalid_token")) {
        showExpired();
        return;
      }

      const passwordErrors = errors.filter((error) => error?.field === "password");
      const reasons = passwordErrors.map(passwordReason);
      if (passwordErrors.length > 0 && reasons.every(Boolean)) {
        passwordReasons = reasons;
        password.setAttribute("aria-invalid", "true");
        stateMessage = "invalid";
        renderStatus();
        password.focus();
        return;
      }
      stateMessage = "retry";
    } catch {
      stateMessage = "retry";
    } finally {
      sending = false;
      if (submit.isConnected) {
        submit.disabled = false;
      }
      renderStatus();
    }
  });

  if (!token) {
    showExpired();
  }
});
