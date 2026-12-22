#!/usr/bin/env node
/**
 * Exports all 28 Power Grid maps (Original & Recharged) and all 3 power plant
 * decks directly from compiled `engine/dist/` into `rust-engine/data/static_data.json`.
 *
 * This guarantees zero transcription errors across ~1,200 cities and ~2,300 edges.
 */
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const ROOT = path.resolve(import.meta.dirname, '../..');
const { maps, mapsRecharged, customMaps } = require(path.join(ROOT, 'engine/dist/src/maps.js'));
const { powerPlants, deck1PowerPlants, alternatePowerPlants } = require(path.join(
    ROOT,
    'engine/dist/src/powerPlants.js'
));
const pkg = require(path.join(ROOT, 'engine/package.json'));

function serializePlant(pp) {
    return {
        number: pp.number,
        type: pp.type,
        cost: pp.cost,
        citiesPowered: pp.citiesPowered,
        storage: pp.storage ?? null,
    };
}

function serializeCity(c) {
    return {
        name: c.name,
        region: c.region,
        transregional: Boolean(c.transregional),
        slotCosts: c.slotCosts ?? null,
        stepSlots: c.stepSlots ?? null,
        singleOccupancy: Boolean(c.singleOccupancy),
        minPlayers: c.minPlayers ?? null,
        island: c.island ?? null,
        connectionCost: c.connectionCost ?? null,
        grid: c.grid ?? null,
        alpine: Boolean(c.alpine),
        strike: c.strike ?? null,
    };
}

function serializeConnection(conn) {
    return {
        nodes: conn.nodes,
        cost: conn.cost,
        ignoreForRegions: Boolean(conn.ignoreForRegions),
    };
}

function serializeMap(m, variant, isCustom) {
    let startingResourcesOriginal = null;
    let startingResourcesRecharged = null;
    if (Array.isArray(m.startingResources)) {
        startingResourcesOriginal = m.startingResources;
        startingResourcesRecharged = m.startingResources;
    } else if (m.startingResources && typeof m.startingResources === 'object') {
        startingResourcesOriginal = m.startingResources.original ?? null;
        startingResourcesRecharged = m.startingResources.recharged ?? null;
    }

    let regionalPowerPlants = null;
    if (m.regionalPowerPlants) {
        regionalPowerPlants = {};
        for (const [reg, list] of Object.entries(m.regionalPowerPlants)) {
            regionalPowerPlants[reg] = list.map(serializePlant);
        }
    }

    return {
        name: m.name,
        variant,
        isCustom,
        cities: m.cities.map(serializeCity),
        connections: m.connections.map(serializeConnection),
        step3Connections: m.step3Connections ? m.step3Connections.map(serializeConnection) : null,
        noUraniumRegions: m.noUraniumRegions ?? [],
        fixedRegions: m.fixedRegions ?? [],
        resupply: m.resupply ?? null,
        resupplyNorth: m.resupplyNorth ?? null,
        startingResourcesOriginal,
        startingResourcesRecharged,
        startingResourcesNorth: m.startingResourcesNorth ?? null,
        startingSupply: m.startingSupply ?? null,
        uraniumMineResupply: m.uraniumMineResupply ?? null,
        coalPrices: m.coalPrices ?? null,
        oilPrices: m.oilPrices ?? null,
        garbagePrices: m.garbagePrices ?? null,
        uraniumPrices: m.uraniumPrices ?? null,
        coalPricesNorth: m.coalPricesNorth ?? null,
        oilPricesNorth: m.oilPricesNorth ?? null,
        garbagePricesNorth: m.garbagePricesNorth ?? null,
        maxPriceAvailable: m.maxPriceAvailable ?? null,
        crossIslandSurcharge: m.crossIslandSurcharge ?? null,
        tribute: m.tribute ?? null,
        startingCities: m.startingCities ?? null,
        paymentTable: m.paymentTable ?? null,
        regionalPowerPlants,
        hasSetupDeck: typeof m.setupDeck === 'function',
        hasBlockSpaces: typeof m.blockSpaces === 'function',
    };
}

const exportedMaps = [];
for (const m of maps) exportedMaps.push(serializeMap(m, 'original', false));
for (const m of mapsRecharged) {
    // Only emit a separate recharged entry if different object from original (USA, Germany, Japan)
    const orig = maps.find((o) => o.name === m.name);
    if (orig !== m) {
        exportedMaps.push(serializeMap(m, 'recharged', false));
    }
}
for (const m of customMaps) exportedMaps.push(serializeMap(m, 'original', true));

const payload = {
    schema: 'pg-static-data-v1',
    engineVersion: pkg.version,
    standardMapOrder: maps.map((m) => m.name),
    customMapOrder: customMaps.map((m) => m.name),
    decks: {
        standard: powerPlants.map(serializePlant),
        deck1: deck1PowerPlants.map(serializePlant),
        deck2: alternatePowerPlants.map(serializePlant),
    },
    maps: exportedMaps,
};

const outFile = path.join(ROOT, 'rust-engine/data/static_data.json');
fs.writeFileSync(outFile, JSON.stringify(payload, null, 2) + '\n');
console.log(
    `Exported ${exportedMaps.length} map entries (${maps.length} standard + ${customMaps.length} custom + ${
        exportedMaps.length - maps.length - customMaps.length
    } recharged overrides) and 3 plant decks to ${path.relative(ROOT, outFile)}`
);
