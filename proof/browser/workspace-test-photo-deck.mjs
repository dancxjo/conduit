import { expect } from "@playwright/test";

export async function serveTestPhotoDeck(page) {
  const photos = await page.evaluate(() => ["red", "green", "blue", "black"].map(color => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 2;
    const context = canvas.getContext("2d");
    context.fillStyle = color;
    context.fillRect(0, 0, 2, 2);
    return canvas.toDataURL("image/png").split(",")[1];
  }));
  const provider = "https://assets.science.nasa.gov/dynamicimage/assets/science/";
  const cors = { "access-control-allow-origin": "*" };
  await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route => route.fulfill({
    headers: cors,
    json: photos.map((_, index) => ({
      date: `2026-11-${24 - index}`, title: `Wallpaper photo ${index + 1}`,
      media_type: "image", hdurl: `${provider}photo-${index}.png`, copyright: "<a href='https://example.invalid/credit'>Test photographer</a>",
    })),
  }));
  await page.route(`${provider}**`, route => {
    const url = new URL(route.request().url());
    const index = Number(url.pathname.match(/photo-(\d)\.png$/u)?.[1]);
    expect(url.search).toBe("?w=1024&h=1024&fit=clip");
    return route.fulfill({
      headers: cors, contentType: "image/png", body: Buffer.from(photos[index], "base64"),
    });
  });
}
