// Read when the site is built: the versions and file names from public/latest.json,
// public/latest-macos.json, and public/latest-android.json (the iPhone app's from
// public/sidestore.json), and each file's size from the release folder when it is there.
import { readFileSync, readdirSync, statSync, existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { pick } from "./assets.js";

// The build runs in website/site, so website/ is one up.
const root = resolve(process.cwd(), "..");
const read = (name) => JSON.parse(readFileSync(join(root, "public", name), "utf8"));

// Sizes of the published files, for when the release folder is not on this computer.
const known = {
  "Needle-Setup-1.6.3.exe": 53322082,
  "Needle-1.6.3-windows-x64.zip": 71228138,
  "Needle-1.6.4-macos.dmg": 53923494,
  "Needle-1.7.0-macos.dmg": 52257872,
  "Needle-1.7.1-macos.dmg": 52262448,
  "Needle-1.7.2-macos.dmg": 52242993,
  "needle_1.6.3_amd64.deb": 52e6,
  "needle-1.6.3-1.x86_64.rpm": 71e6,
  "Needle-Setup-1.7.1.exe": 52241335,
  "Needle-1.7.1-windows-x64.zip": 69413385,
  "needle_1.7.1_amd64.deb": 52146992,
  "needle-1.7.1-1.x86_64.rpm": 70777181,
  "Needle-1.7.0-android-arm64-release.apk": 35846232,
  "Needle-1.7.0-android-x86_64-release.apk": 36649033,
  "Needle-1.7.1-android-arm64-release.apk": 35928152,
  "Needle-1.7.1-android-x86_64-release.apk": 36722761,
  "Needle-Setup-1.8.0.exe": 52577241,
  "Needle-1.8.0-windows-x64.zip": 69911126,
  "needle_1.8.0_amd64.deb": 52313320,
  "needle-1.8.0-1.x86_64.rpm": 71057895,
  "Needle-1.8.0-macos.dmg": 52998501,
  "Needle-1.8.0-android-arm64-release.apk": 36030552,
  "Needle-1.8.0-android-x86_64-release.apk": 36866121,
  "Needle-1.8.0-android-armv7-release.apk": 34035810,
  "Needle-Setup-2.0.0.exe": 55467366,
  "Needle-2.0.0-windows-x64.zip": 75350129,
  "needle_2.0.0_amd64.deb": 55765262,
  "needle-2.0.0-1.x86_64.rpm": 76988381,
  "Needle-2.0.0-macos.dmg": 59327533,
  "Needle-2.0.0-android-arm64-release.apk": 46725830,
  "Needle-2.0.0-android-x86_64-release.apk": 48040625,
  "Needle-2.0.0-android-armv7-release.apk": 43825876,
  "Needle-Setup-2.0.1.exe": 55467285,
  "Needle-2.0.1-windows-x64.zip": 75362059,
  "needle_2.0.1_amd64.deb": 55734018,
  "needle-2.0.1-1.x86_64.rpm": 76971472,
  "Needle-2.0.1-android-arm64-release.apk": 46750406,
  "Needle-2.0.1-android-x86_64-release.apk": 48040625,
  "Needle-2.0.1-android-armv7-release.apk": 43850452,
  "Needle-Setup-2.0.2.exe": 55550455,
  "Needle-2.0.2-windows-x64.zip": 77882368,
  "needle_2.0.2_amd64.deb": 55679146,
  "needle-2.0.2-1.x86_64.rpm": 77035160,
  "Needle-2.0.2-macos.dmg": 59417853,
  "Needle-2.0.2-android-arm64-release.apk": 46774982,
  "Needle-2.0.2-android-x86_64-release.apk": 48093873,
  "Needle-2.0.2-android-armv7-release.apk": 43883220,
  "Needle-Setup-2.0.3.exe": 55552793,
  "Needle-2.0.3-windows-x64.zip": 77878755,
  "needle_2.0.3_amd64.deb": 55847580,
  "needle-2.0.3-1.x86_64.rpm": 77145966,
  "Needle-2.0.3-android-arm64-release.apk": 46774982,
  "Needle-2.0.3-android-x86_64-release.apk": 48089777,
  "Needle-2.0.3-android-armv7-release.apk": 43879124,
  "Needle-Setup-2.0.4.exe": 55607444,
  "Needle-2.0.4-windows-x64.zip": 75542560,
  "needle_2.0.4_amd64.deb": 55843344,
  "needle-2.0.4-1.x86_64.rpm": 77179515,
  "Needle-2.0.4-macos.dmg": 59739070,
  "Needle-2.0.4-android-arm64-release.apk": 46906054,
  "Needle-2.0.4-android-x86_64-release.apk": 48216753,
  "Needle-2.0.4-android-armv7-release.apk": 43997908,
  "Needle-Setup-2.0.6.exe": 56171241,
  "Needle-2.0.6-windows-x64.zip": 76360565,
  "needle_2.0.6_amd64.deb": 56497920,
  "needle-2.0.6-1.x86_64.rpm": 77979028,
  "Needle-2.0.6-macos.dmg": 60548846,
  "Needle-2.0.6-android-arm64-release.apk": 47156191,
  "Needle-2.0.6-android-x86_64-release.apk": 48438218,
  "Needle-2.0.6-android-armv7-release.apk": 44215277,
  "Needle-Setup-2.0.7.exe": 56265271,
  "Needle-2.0.7-windows-x64.zip": 76511607,
  "needle_2.0.7_amd64.deb": 56489868,
  "needle-2.0.7-1.x86_64.rpm": 78188200,
  "Needle-2.0.7-macos.dmg": 60907773,
  "Needle-2.0.7-android-arm64-release.apk": 47332319,
  "Needle-2.0.7-android-x86_64-release.apk": 48647114,
  "Needle-2.0.7-android-armv7-release.apk": 44395501,
  "Needle-Setup-2.1.0.exe": 59767099,
  "Needle-2.1.0-windows-x64.zip": 81456996,
  "needle_2.1.0_amd64.deb": 59666278,
  "needle-2.1.0-1.x86_64.rpm": 81960833,
  "Needle-2.1.0-macos.dmg": 66676929,
  "Needle-2.1.0-android-arm64-release.apk": 51199191,
  "Needle-2.1.0-android-x86_64-release.apk": 52583618,
  "Needle-2.1.0-android-armv7-release.apk": 48168165,
  "Needle-Setup-2.1.1.exe": 60570660,
  "Needle-2.1.1-windows-x64.zip": 82566464,
  "needle_2.1.1_amd64.deb": 60950046,
  "needle-2.1.1-1.x86_64.rpm": 84081933,
  "Needle-2.1.1-macos.dmg": 68585525,
  "Needle-2.1.1-android-arm64-release.apk": 52067599,
  "Needle-2.1.1-android-x86_64-release.apk": 53480698,
  "Needle-2.1.1-android-armv7-release.apk": 48774429,
  "Needle-Setup-2.1.2.exe": 61396859,
  "Needle-2.1.2-windows-x64.zip": 84737357,
  "needle_2.1.2_amd64.deb": 61972166,
  "needle-2.1.2-1.x86_64.rpm": 86280716,
  "Needle-2.1.2-macos.dmg": 72075466,
  "Needle-2.1.2-android-arm64-release.apk": 53869839,
  "Needle-2.1.2-android-x86_64-release.apk": 55512314,
  "Needle-2.1.2-android-armv7-release.apk": 50621725,
  "Needle-Setup-2.2.0.exe": 61570272,
  "Needle-2.2.0-windows-x64.zip": 84972966,
  "needle_2.2.0_amd64.deb": 62212744,
  "needle-2.2.0-1.x86_64.rpm": 86610559,
  "Needle-2.2.0-macos.dmg": 72284218,
  "Needle-2.2.0-android-arm64-release.apk": 57114011,
  "Needle-2.2.0-android-x86_64-release.apk": 58576262,
  "Needle-2.2.0-android-armv7-release.apk": 53861801,
  "Needle-Setup-2.2.1.exe": 61684861,
  "Needle-2.2.1-windows-x64.zip": 88018643,
  "needle_2.2.1_amd64.deb": 62338234,
  "needle-2.2.1-1.x86_64.rpm": 86757552,
  "Needle-2.2.1-macos.dmg": 72466596,
  "Needle-2.2.1-android-arm64-release.apk": 57224603,
  "Needle-2.2.1-android-x86_64-release.apk": 58707334,
  "Needle-2.2.1-android-armv7-release.apk": 53988777,
  "Needle-Setup-2.3.0.exe": 62167308,
  "Needle-2.3.0-windows-x64.zip": 88585557,
  "needle_2.3.0_amd64.deb": 62823928,
  "needle-2.3.0-1.x86_64.rpm": 87301429,
  "Needle-2.3.0-macos.dmg": 71912068,
  "Needle-2.3.0-android-arm64-release.apk": 57384347,
  "Needle-2.3.0-android-x86_64-release.apk": 58846598,
  "Needle-2.3.0-android-armv7-release.apk": 54087081,
  "Needle-Setup-2.3.1.exe": 62156894,
  "Needle-2.3.1-windows-x64.zip": 88550794,
  "needle_2.3.1_amd64.deb": 62803904,
  "needle-2.3.1-1.x86_64.rpm": 87332374,
  "Needle-2.3.1-android-arm64-release.apk": 57384347,
  "Needle-2.3.1-android-x86_64-release.apk": 58846598,
  "Needle-2.3.1-android-armv7-release.apk": 54087081,
};

const readIfThere = (name) => (existsSync(join(root, "public", name)) ? read(name) : null);

function findSize(name) {
  const dist = join(root, "..", "dist");
  const look = (dir, depth) => {
    if (!existsSync(dir)) return 0;
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isFile() && entry.name === name) return statSync(path).size;
      if (entry.isDirectory() && depth > 0) {
        const size = look(path, depth - 1);
        if (size) return size;
      }
    }
    return 0;
  };
  return look(dist, 2) || known[name] || 0;
}

export function release() {
  const { files, version, macVersion, androidVersion } = pick(read("latest.json"), read("latest-macos.json"), readIfThere("latest-android.json"));
  const sizes = {};
  for (const [kind, name] of Object.entries(files)) {
    const bytes = findSize(name);
    if (bytes) sizes[kind] = `${Math.round(bytes / 1e6)} MB`;
  }
  // The iPhone app, for SideStore and AltStore: its newest version is first.
  const iphone = readIfThere("sidestore.json")?.apps?.[0]?.versions?.[0];
  if (iphone) {
    files.ipa = iphone.downloadURL.split("/").pop();
    sizes.ipa = `${Math.round(iphone.size / 1e6)} MB`;
  }
  return { files, sizes, version, macVersion, androidVersion, iphoneVersion: iphone?.version ?? "" };
}
