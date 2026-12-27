// Use the same local input fixtures as the Chromium tests.
const { app, BrowserWindow, Menu } = require("electron");
const page = new URL(process.argv.at(-1).replace(/^--app=/, ""));
if (page.hostname !== "127.0.0.1" || page.protocol !== "http:") {
    throw new Error("Expected a loopback test page");
}
let window;
app.whenReady().then(async () => {
    Menu.setApplicationMenu(null);
    window = new BrowserWindow({
        width: 1000, height: 800,
        webPreferences: { sandbox: true, nodeIntegration: false, contextIsolation: true }
    });
    await window.loadURL(page.href);
    window.focus();
    window.webContents.focus();
});
app.on("window-all-closed", () => app.quit());
