const token = new URLSearchParams(window.location.search).get("token");
window.history.replaceState(null, "", window.location.pathname);

const stylesheet = document.createElement("link");
stylesheet.rel = "stylesheet";
stylesheet.href = "/reset-password/page.css";
document.head.append(stylesheet);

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
  let sending = false;

  function clearError(input, message) {
    message.textContent = "";
    input.setAttribute("aria-invalid", "false");
  }

  function showExpired() {
    form.hidden = true;
    intro.hidden = true;
    state.textContent = "Tautan ini sudah tidak berlaku. Minta tautan baru lewat Lupa password.";
    state.focus();
  }

  function showRetry() {
    state.textContent = "Tidak dapat menyimpan password saat ini. Coba lagi.";
  }

  function translatePasswordError(error) {
    if (error.code === "required") {
      return "Password baru wajib diisi.";
    }
    if (error.code === "invalid_format") {
      return "Password baru harus berbeda dari password saat ini.";
    }
    if (error.code !== "weak_password" || typeof error.message !== "string") {
      return null;
    }

    const reasons = [
      ["no longer than 72 bytes", "Password terlalu panjang. Gunakan lebih sedikit karakter khusus atau emoji."],
      ["at least 8 characters", "Password baru harus memiliki minimal 8 karakter."],
      ["at most 64 characters", "Password baru maksimal 64 karakter."],
      ["at least 1 lowercase", "Tambahkan minimal satu huruf kecil (a–z)."],
      ["at least 1 uppercase", "Tambahkan minimal satu huruf besar (A–Z)."],
      ["at least 1 number", "Tambahkan minimal satu angka (0–9)."],
      ["at least 1 symbol", "Tambahkan minimal satu simbol."],
      ["personal information", "Jangan gunakan nama lengkap, bagian nama yang terdiri dari 3 karakter atau lebih, atau bagian alamat email sebelum @ yang terdiri dari 3 karakter atau lebih."],
      ["sequential characters", "Hindari tiga huruf atau angka naik atau turun berurutan."],
      ["too many repeated digits", "Jangan gunakan tiga angka sama berturut-turut."],
    ];
    return reasons.find(([fragment]) => error.message.includes(fragment))?.[1] ?? null;
  }

  function showPasswordErrors(reasons) {
    passwordError.textContent = reasons.join("\n");
    password.setAttribute("aria-invalid", "true");
    state.textContent = "Password baru belum memenuhi ketentuan.";
    password.focus();
  }

  toggle.addEventListener("click", () => {
    const visible = toggle.getAttribute("aria-pressed") !== "true";
    password.type = visible ? "text" : "password";
    confirmation.type = visible ? "text" : "password";
    toggle.setAttribute("aria-pressed", String(visible));
    toggle.textContent = visible ? "Sembunyikan password" : "Tampilkan password";
  });

  password.addEventListener("input", () => clearError(password, passwordError));
  confirmation.addEventListener("input", () => clearError(confirmation, confirmationError));

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (sending) {
      return;
    }
    clearError(password, passwordError);
    clearError(confirmation, confirmationError);
    state.textContent = "";

    if (password.value !== confirmation.value) {
      confirmationError.textContent = "Password yang kamu masukkan belum sama.";
      confirmation.setAttribute("aria-invalid", "true");
      confirmation.focus();
      return;
    }

    sending = true;
    submit.disabled = true;
    submit.textContent = "Menyimpan…";
    state.textContent = "Sedang menyimpan password baru…";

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
        panel.setAttribute("aria-label", "Status atur ulang password");
        state.className = "notice success";
        state.textContent = "Password berhasil disimpan. Buka aplikasi Keelwatch dan masuk.";
        state.focus();
        return;
      }

      if (response.status !== 400) {
        showRetry();
        return;
      }

      const errors = Array.isArray(result?.error) ? result.error : [];
      if (errors.some((error) => error?.field === "token" && error?.code === "invalid_token")) {
        showExpired();
        return;
      }

      const passwordErrors = errors.filter((error) => error?.field === "password");
      const reasons = passwordErrors.map(translatePasswordError);
      if (passwordErrors.length > 0 && reasons.every(Boolean)) {
        showPasswordErrors(reasons);
        return;
      }
      showRetry();
    } catch {
      showRetry();
    } finally {
      sending = false;
      if (submit.isConnected) {
        submit.disabled = false;
        submit.textContent = "Simpan password baru";
      }
    }
  });

  if (!token) {
    showExpired();
  }
});
