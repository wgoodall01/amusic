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
console.log(`  works ${report.works}  comps ${count("comp")}  recs ${count("rec")}  spans ${count("span")}  media ${count("media")}  releases ${count("release")}`);
console.log(`  people ${count("person")}  ensembles ${count("ensemble")}  credits ${count("credit")}`);
console.log(`  tags ${count("tag")}  aliases ${count("tag_alias")}  implications ${count("tag_implication")}  taggings ${count("tagging")}  effective ${count("node_tag")}`);
db.close();
