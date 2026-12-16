async function countDownloads() {
  let total = 0;
  const signal = AbortSignal.timeout(10000);
  for (let page = 1; ; page++) {
    const response = await fetch(`https://api.github.com/repos/Leuconoe/keyfolio/releases?per_page=100&page=${page}`, { signal });
    if (!response.ok) return;
    const releases = await response.json();
    for (const release of releases) {
      if (release.draft || release.prerelease) continue;
      for (const asset of release.assets) {
        if (/^Keyfolio-v.+-(windows-x64|macos-universal)\.zip$/.test(asset.name)) {
          if (!Number.isSafeInteger(asset.download_count) || asset.download_count < 0) return;
          total += asset.download_count;
        }
      }
    }
    if (releases.length < 100) break;
  }
  const count = document.getElementById("download-count");
  count.textContent = total.toLocaleString("ko-KR") + "회";
  count.parentElement.hidden = false;
}
// GitHub에 연결할 수 없어도 다운로드 링크는 그대로 동작한다.
countDownloads().catch(() => {});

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
