import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const STANDARD = {
  ISC: 'Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.\n\nTHE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.',
  MIT: 'Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.',
  "MIT-0":
    'Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\n\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.',
  "CC0-1.0":
    'Creative Commons Legal Code\n\nCC0 1.0 Universal\n\n    CREATIVE COMMONS CORPORATION IS NOT A LAW FIRM AND DOES NOT PROVIDE\n    LEGAL SERVICES. DISTRIBUTION OF THIS DOCUMENT DOES NOT CREATE AN\n    ATTORNEY-CLIENT RELATIONSHIP. CREATIVE COMMONS PROVIDES THIS\n    INFORMATION ON AN "AS-IS" BASIS. CREATIVE COMMONS MAKES NO WARRANTIES\n    REGARDING THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS\n    PROVIDED HEREUNDER, AND DISCLAIMS LIABILITY FOR DAMAGES RESULTING FROM\n    THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS PROVIDED\n    HEREUNDER.\n\nStatement of Purpose\n\nThe laws of most jurisdictions throughout the world automatically confer\nexclusive Copyright and Related Rights (defined below) upon the creator\nand subsequent owner(s) (each and all, an "owner") of an original work of\nauthorship and/or a database (each, a "Work").\n\nCertain owners wish to permanently relinquish those rights to a Work for\nthe purpose of contributing to a commons of creative, cultural and\nscientific works ("Commons") that the public can reliably and without fear\nof later claims of infringement build upon, modify, incorporate in other\nworks, reuse and redistribute as freely as possible in any form whatsoever\nand for any purposes, including without limitation commercial purposes.\nThese owners may contribute to the Commons to promote the ideal of a free\nculture and the further production of creative, cultural and scientific\nworks, or to gain reputation or greater distribution for their Work in\npart through the use and efforts of others.\n\nFor these and/or other purposes and motivations, and without any\nexpectation of additional consideration or compensation, the person\nassociating CC0 with a Work (the "Affirmer"), to the extent that he or she\nis an owner of Copyright and Related Rights in the Work, voluntarily\nelects to apply CC0 to the Work and publicly distribute the Work under its\nterms, with knowledge of his or her Copyright and Related Rights in the\nWork and the meaning and intended legal effect of CC0 on those rights.\n\n1. Copyright and Related Rights. A Work made available under CC0 may be\nprotected by copyright and related or neighboring rights ("Copyright and\nRelated Rights"). Copyright and Related Rights include, but are not\nlimited to, the following:\n\n  i. the right to reproduce, adapt, distribute, perform, display,\n     communicate, and translate a Work;\n ii. moral rights retained by the original author(s) and/or performer(s);\niii. publicity and privacy rights pertaining to a person\'s image or\n     likeness depicted in a Work;\n iv. rights protecting against unfair competition in regards to a Work,\n     subject to the limitations in paragraph 4(a), below;\n  v. rights protecting the extraction, dissemination, use and reuse of data\n     in a Work;\n vi. database rights (such as those arising under Directive 96/9/EC of the\n     European Parliament and of the Council of 11 March 1996 on the legal\n     protection of databases, and under any national implementation\n     thereof, including any amended or successor version of such\n     directive); and\nvii. other similar, equivalent or corresponding rights throughout the\n     world based on applicable law or treaty, and any national\n     implementations thereof.\n\n2. Waiver. To the greatest extent permitted by, but not in contravention\nof, applicable law, Affirmer hereby overtly, fully, permanently,\nirrevocably and unconditionally waives, abandons, and surrenders all of\nAffirmer\'s Copyright and Related Rights and associated claims and causes\nof action, whether now known or unknown (including existing as well as\nfuture claims and causes of action), in the Work (i) in all territories\nworldwide, (ii) for the maximum duration provided by applicable law or\ntreaty (including future time extensions), (iii) in any current or future\nmedium and for any number of copies, and (iv) for any purpose whatsoever,\nincluding without limitation commercial, advertising or promotional\npurposes (the "Waiver"). Affirmer makes the Waiver for the benefit of each\nmember of the public at large and to the detriment of Affirmer\'s heirs and\nsuccessors, fully intending that such Waiver shall not be subject to\nrevocation, rescission, cancellation, termination, or any other legal or\nequitable action to disrupt the quiet enjoyment of the Work by the public\nas contemplated by Affirmer\'s express Statement of Purpose.\n\n3. Public License Fallback. Should any part of the Waiver for any reason\nbe judged legally invalid or ineffective under applicable law, then the\nWaiver shall be preserved to the maximum extent permitted taking into\naccount Affirmer\'s express Statement of Purpose. In addition, to the\nextent the Waiver is so judged Affirmer hereby grants to each affected\nperson a royalty-free, non transferable, non sublicensable, non exclusive,\nirrevocable and unconditional license to exercise Affirmer\'s Copyright and\nRelated Rights in the Work (i) in all territories worldwide, (ii) for the\nmaximum duration provided by applicable law or treaty (including future\ntime extensions), (iii) in any current or future medium and for any number\nof copies, and (iv) for any purpose whatsoever, including without\nlimitation commercial, advertising or promotional purposes (the\n"License"). The License shall be deemed effective as of the date CC0 was\napplied by Affirmer to the Work. Should any part of the License for any\nreason be judged legally invalid or ineffective under applicable law, such\npartial invalidity or ineffectiveness shall not invalidate the remainder\nof the License, and in such case Affirmer hereby affirms that he or she\nwill not (i) exercise any of his or her remaining Copyright and Related\nRights in the Work or (ii) assert any associated claims and causes of\naction with respect to the Work, in either case contrary to Affirmer\'s\nexpress Statement of Purpose.\n\n4. Limitations and Disclaimers.\n\n a. No trademark or patent rights held by Affirmer are waived, abandoned,\n    surrendered, licensed or otherwise affected by this document.\n b. Affirmer offers the Work as-is and makes no representations or\n    warranties of any kind concerning the Work, express, implied,\n    statutory or otherwise, including without limitation warranties of\n    title, merchantability, fitness for a particular purpose, non\n    infringement, or the absence of latent or other defects, accuracy, or\n    the present or absence of errors, whether or not discoverable, all to\n    the greatest extent permissible under applicable law.\n c. Affirmer disclaims responsibility for clearing rights of other persons\n    that may apply to the Work or any use thereof, including without\n    limitation any person\'s Copyright and Related Rights in the Work.\n    Further, Affirmer disclaims responsibility for obtaining any necessary\n    consents, permissions or other rights required for any use of the\n    Work.\n d. Affirmer understands and acknowledges that Creative Commons is not a\n    party to this document and has no duty or obligation with respect to\n    this CC0 or use of the Work.',
};

const readJson = (p) => JSON.parse(readFileSync(p, "utf8"));
const fail = (msg) => {
  throw new Error(msg);
};
const rejectUnused = (label) => {
  if (label === "sharp" || label.startsWith("@img/"))
    fail(`Unused package must not be shipped: ${label}`);
};
const licenseFiles = (dir) =>
  !dir || !existsSync(dir)
    ? []
    : readdirSync(dir)
        .filter((f) => /^(licen[cs]e|notice|copying|ofl)(\.|$)/i.test(f))
        .sort()
        .map((f) => readFileSync(join(dir, f), "utf8").trim());
const hasFonts = (dir) =>
  Boolean(dir && existsSync(dir)) &&
  readdirSync(dir, { recursive: true }).some((f) =>
    /\.(woff2?|ttf|otf)$/i.test(String(f)),
  );
const packageNames = (dir, out) => {
  if (!existsSync(dir)) return;
  for (const n of readdirSync(dir)) {
    if (n === ".bin" || n === ".pnpm") continue;
    if (n.startsWith("@"))
      for (const s of readdirSync(join(dir, n))) out.add(`${n}/${s}`);
    else out.add(n);
  }
};
const walkFiles = (dir, out = []) => {
  if (!existsSync(dir)) return out;
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) walkFiles(p, out);
    else out.push(p);
  }
  return out;
};

export function loadAllowed(root) {
  const allow = JSON.parse(
    readFileSync(join(root, "deny.toml"), "utf8").match(
      /^allow\s*=\s*(\[[^\]]+\])/m,
    )[1],
  );
  return {
    allowed: new Set([...allow, "BlueOak-1.0.0", "CC0-1.0"]),
    standard: {
      ...STANDARD,
      "Apache-2.0": readFileSync(join(root, "LICENSE"), "utf8").trim(),
    },
  };
}

export function checkPackage(
  entries,
  policy,
  { label, version, lic, author, pkgDir, srcDir, fallback },
) {
  const key = `${label}@${version || ""}`;
  if (entries.has(key)) return;
  rejectUnused(label);
  const files = [
    ...new Set(
      (srcDir && srcDir !== pkgDir ? [pkgDir, srcDir] : [pkgDir]).flatMap(
        licenseFiles,
      ),
    ),
  ];
  let resolved = lic;
  if (!resolved) {
    if (fallback && !files.length)
      return entries.set(key, {
        label,
        version,
        lic: fallback.lic,
        text: fallback.text,
      });
    if (
      label.startsWith("next/dist/compiled/") &&
      /^(?:\(?The )?MIT License/i.test(files[0] || "")
    )
      resolved = "MIT";
    else fail(`No license declared for ${label}`);
  }
  if (
    !policy.allowed.has(resolved) &&
    !(resolved === "OFL-1.1" && hasFonts(srcDir || pkgDir))
  )
    fail(`Disallowed license ${resolved} for ${label}`);
  const text = files.length
    ? files.join("\n\n")
    : policy.standard[resolved]
      ? `${author ? `Copyright ${author}\n\n` : ""}${policy.standard[resolved]}`
      : fail(`Missing license text for ${label} (${resolved})`);
  entries.set(key, { label, version, lic: resolved, text });
}

export function generateWebNotices({
  root = fileURLToPath(new URL("..", import.meta.url)),
  appDir = join(root, "apps/app"),
  out = join(appDir, ".next/THIRD-PARTY-NOTICES-WEB.txt"),
} = {}) {
  const policy = loadAllowed(root);
  const standalone = join(appDir, ".next/standalone");
  const pnpmDir = join(standalone, "node_modules/.pnpm");
  const shipped = new Set();
  packageNames(join(standalone, "node_modules"), shipped);
  if (existsSync(pnpmDir))
    for (const d of readdirSync(pnpmDir))
      packageNames(join(pnpmDir, d, "node_modules"), shipped);
  const pnpm = (args) =>
    JSON.parse(
      execFileSync("pnpm", ["--filter", ...args], {
        cwd: root,
        encoding: "utf8",
      }),
    );
  const walkDeps = (deps) => {
    for (const [n, info] of Object.entries(deps || {})) {
      if (!n.startsWith("@lorebay/")) shipped.add(n);
      if (n !== "next") walkDeps(info.dependencies);
    }
  };
  walkDeps(
    pnpm(["@lorebay/app", "list", "--prod", "--depth", "Infinity", "--json"])[0]
      ?.dependencies,
  );
  const compiledBundled = new Set(
    existsSync(join(appDir, ".next/server/app"))
      ? ["react", "react-dom", "scheduler"]
      : [],
  );
  for (const file of [
    ...walkFiles(join(appDir, ".next/server")),
    ...walkFiles(join(appDir, ".next/static")),
  ]) {
    if (/\.(?:js|mjs|cjs)$/.test(file)) {
      for (const m of readFileSync(file, "utf8").matchAll(
        /next\/dist\/compiled\/((?:@[^/"'` )\\]+\/)?[^/"'` )\\]+)/g,
      ))
        compiledBundled.add(m[1]);
    } else if (file.endsWith(".map")) {
      const map = readJson(file);
      for (const raw of [
        ...(map.sources || []),
        ...(map.sections || []).flatMap((s) => s.map?.sources || []),
      ]) {
        const s = decodeURIComponent(raw);
        const comp = s.match(/next\/dist\/compiled\/((?:@[^/]+\/)?[^/]+)/);
        if (comp) compiledBundled.add(comp[1]);
        const pn = s.match(/node_modules\/\.pnpm\/(@[^/@]+\+[^/@]+|[^/@]+)@/);
        if (pn) shipped.add(pn[1].replace("+", "/"));
      }
    }
  }
  const entries = new Map();
  const seen = new Set();
  for (const [lic, items] of Object.entries(
    pnpm(["@lorebay/app...", "licenses", "list", "--prod", "--json"]),
  )) {
    for (const item of items) {
      if (!shipped.has(item.name)) continue;
      seen.add(item.name);
      checkPackage(entries, policy, {
        label: item.name,
        version: (item.versions || []).join(", "),
        lic: lic === "Unknown" ? "" : item.license,
        author: item.author,
        pkgDir: item.paths?.[0],
        srcDir: item.paths?.[0],
      });
    }
  }
  for (const name of shipped) {
    rejectUnused(name);
    if (!seen.has(name))
      fail(`Missing license metadata for shipped package: ${name}`);
  }
  const nextNotice = [...entries.values()].find((e) => e.label === "next");
  const nextStore = existsSync(pnpmDir)
    ? readdirSync(pnpmDir).find((d) => d.startsWith("next@"))
    : null;
  if (nextStore) {
    const comp = join(pnpmDir, nextStore, "node_modules/next/dist/compiled");
    const srcComp = join(
      root,
      "node_modules/.pnpm",
      nextStore,
      "node_modules/next/dist/compiled",
    );
    const compiled = new Set(compiledBundled);
    packageNames(comp, compiled);
    for (const sub of [...compiled].sort()) {
      const subDir = existsSync(join(comp, sub))
        ? join(comp, sub)
        : join(srcComp, sub);
      const pj = readdirSync(subDir, { recursive: true }).find(
        (f) =>
          String(f) === "package.json" || String(f).endsWith("/package.json"),
      );
      const target = pj ? dirname(join(subDir, String(pj))) : subDir;
      const srcTarget = pj
        ? dirname(join(srcComp, sub, String(pj)))
        : join(srcComp, sub);
      const pkg = pj ? readJson(join(target, "package.json")) : {};
      checkPackage(entries, policy, {
        label: `next/dist/compiled/${sub}`,
        version: pkg.version || "",
        lic: pkg.license,
        author: typeof pkg.author === "string" ? pkg.author : pkg.author?.name,
        pkgDir: target,
        srcDir: existsSync(srcTarget) ? srcTarget : target,
        fallback: pj ? null : nextNotice,
      });
    }
  }
  const groups = new Map();
  for (const e of [...entries.values()].sort((a, b) =>
    a.label.localeCompare(b.label),
  )) {
    const k = `${e.lic}\0${e.text}`;
    if (!groups.has(k)) groups.set(k, { lic: e.lic, text: e.text, pkgs: [] });
    groups.get(k).pkgs.push(`- ${e.label}${e.version ? ` ${e.version}` : ""}`);
  }
  writeFileSync(
    out,
    "# Third-party notices\n\n" +
      [...groups.values()]
        .map((g) => `## ${g.lic}\n\n${g.pkgs.join("\n")}\n\n${g.text}\n`)
        .join("\n"),
  );
  return [...entries.values()];
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href
) {
  try {
    const [root, appDir, out] = process.argv.slice(2);
    generateWebNotices({ root, appDir, out });
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}
