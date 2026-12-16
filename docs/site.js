const slider = document.getElementById("mounted");
slider.addEventListener("input", () => {
  document.getElementById("used").value = slider.value;
  document.getElementById("left").value = slider.max - slider.value;
});

const copy = document.getElementById("copy");
let reset;
copy.addEventListener("click", async () => {
  const command = document.getElementById("command");
  try {
    await navigator.clipboard.writeText(command.textContent);
    copy.textContent = "복사됨";
  } catch {
    const range = document.createRange();
    range.selectNodeContents(command);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    copy.textContent = "Ctrl+C";
  }
  clearTimeout(reset);
  reset = setTimeout(() => { copy.textContent = "복사"; }, 2200);
});
