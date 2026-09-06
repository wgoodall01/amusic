/**
 * Build data/amusic.sqlite from the vocabulary + the curated sample + the iTunes export.
 * Usage: bun scripts/build-db.ts [library.xml] [out.sqlite]
 */
import { rmSync } from "node:fs";
import { AmusicDb } from "../src/db/db.ts";
import { loadLibrary } from "../src/itunes/library.ts";
import { buildSample } from "../src/seed/build.ts";
import { SAMPLE } from "../src/seed/sample.ts";
import { seedVocabulary } from "../src/seed/vocabulary.ts";

const xmlPath = process.argv[2] ?? "data/iTunes Library.xml";
const outPath = process.argv[3] ?? "data/amusic.sqlite";

for (const suffix of ["", "-wal", "-shm"]) rmSync(outPath + suffix, { force: true });

const t0 = performance.now();
const db = new AmusicDb(outPath);
seedVocabulary(db);
const lib = loadLibrary(xmlPath);
const report = buildSample(db, lib, SAMPLE);

const count = (table: string) => (db.db.query(`SELECT COUNT(*) AS n FROM ${table}`).get() as { n: number }).n;
console.log(`built ${outPath} in ${Math.round(performance.now() - t0)} ms`);
const kinds = db.db.query("SELECT kind, COUNT(*) AS n FROM node_v GROUP BY kind ORDER BY kind").all() as { kind: string; n: number }[];
console.log(`  things: ${kinds.map((k) => `${k.kind} ${k.n}`).join("  ")}`);
console.log(`  works ${report.works}  links ${count("link")}  handles ${count("handle")}`);
console.log(`  implications ${count("tag_implication")}  taggings ${count("tagging")}  properties ${count("property")}`);
db.db.exec("PRAGMA wal_checkpoint(TRUNCATE)");
db.close();
