// Writes golden.json with openapi-bridge-typescript. Copy this file into that project and run:
//   node golden.mjs ../openapi-bridge-rust/tests/fixtures/golden.json ../openapi-bridge-rust/tests/fixtures
import fs from 'node:fs';
import { Model, ModelSet } from 'model-algebra-common';
import { OpenApiSetBridge, OpenApiBridge } from './dist/index.js';
const [, , out, fixtures] = process.argv;
const read = name => JSON.parse(fs.readFileSync(`${fixtures}/${name}`, 'utf-8'));
const models = json => new ModelSet(json.map(m => new Model(structuredClone(m))));
const events = read('events.json');
const shop = ['user', 'delivery_type', 'discount', 'product', 'order'].map(n => read(`examples/shop_database/${n}.json`));
const docs = {
  events: new OpenApiSetBridge().toTarget(models(events)),
  events_options: new OpenApiSetBridge({ title: 'Events API', version: '3.0.0', description: 'd', servers: [{ url: 'https://api.example.com/v3' }], etags: true, pageLinks: true, paths: { Venue: '/places' }, defaultPageSize: 50, maxPageSize: 500, operations: ['list', 'read', 'update'] }).toTarget(models(events)),
  shop: new OpenApiSetBridge().toTarget(models(shop)),
  all_types: new OpenApiSetBridge().toTarget(models([read('examples/all_types_model.json')])),
  user_core: new OpenApiSetBridge().toTarget(models([read('examples/user_core_add_extended.json')])),
  person: new OpenApiBridge().toTarget(new Model(read('examples/person_search_model.json'))),
  venue: new OpenApiBridge().toTarget(new Model(structuredClone(events[0]))),
};
fs.writeFileSync(out, JSON.stringify(docs, null, 2));
