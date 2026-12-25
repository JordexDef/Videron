// Geometry only. Note text, appearance and tags come from the bundled demo.json.
import { writeFileSync } from 'node:fs';
import { demoWorkspace, spaceNames } from '../../Videron/frontend/data.js';
import { migrateContourFolders } from '../../Videron/frontend/folder-migration.js';
import { projectMapFolders } from '../../Videron/frontend/map-folder-model.js';

const sample = demoWorkspace();
migrateContourFolders(sample);
const { markers, owners } = projectMapFolders(sample.notes, sample.areas);
if (markers.length !== sample.areas.length || sample.areas.some(area => area.parentId != null)) {
    throw Error('Review folder fixture for nested folders or grids before regenerating');
}
const folders = sample.areas.map(({id, name, anchor}) => ({
    id, title: name, x: anchor.x, y: anchor.y,
}));
const positions = {};
const outgoing = [];
const byId = new Map(sample.notes.map(n => [n.id, n]));
for (const { id, areaId, x, y, links, sealed } of sample.notes) {
    if (sealed || !id.startsWith('demo-') || !Number.isFinite(x) || !Number.isFinite(y)) {
        throw Error('Invalid demo position');
    }
    positions[id] = [x, y];
    for (const to of links) {
        const target = byId.get(to);
        if (!target) throw Error('Missing target in demo');
        // Within a scene the graph uses unordered edges. Keep the original direction
        // of links crossing from one map to another for navigation between notes.
        if (owners.get(areaId) !== owners.get(target.areaId)) outgoing.push([id, to]);
    }
}
const data = { title: spaceNames.demo, folders, positions, outgoing };
writeFileSync(new URL('../fixtures/folders.json', import.meta.url), JSON.stringify(data, null, 2) + '\n');
