<template>
    <g @click="onPickCoord">
        <!-- Dev-only backdrop for coord-picking. See GameMap.devBackdrop. -->
        <image
            v-if="devBackdrop"
            :href="devBackdrop.src"
            x="0"
            y="0"
            :width="devBackdrop.width"
            :height="devBackdrop.height"
            :opacity="devBackdrop.opacity != null ? devBackdrop.opacity : 0.5"
        />

        <template v-for="city in cities">
            <circle
                v-if="city.connectionCost == null"
                :key="city.name + '_region'"
                r="25"
                :cx="city.x"
                :cy="city.y"
                :fill="city.region"
                stroke="black"
            >
                <title>{{ city.name }}</title>
            </circle>
            <circle
                v-if="city.connectionCost == null"
                :key="city.name + '_circle'"
                r="20"
                :cx="city.x"
                :cy="city.y"
                fill="gray"
                stroke="black"
            >
                <title>{{ city.name }}</title>
            </circle>
        </template>

        <g v-if="preferences.colorBlind" class="region-borders" pointer-events="none">
            <g
                v-for="city in regionBorderCities"
                :key="city.name + '_regionBorder'"
                :transform="`translate(${city.x}, ${city.y}) rotate(${city.connectionCost == null ? 0 : 45})`"
            >
                <path :d="regionBorderPath(city)" fill="none" stroke="#fffbe9" stroke-width="3.5" />
                <path
                    class="region-border"
                    :data-region="city.region"
                    :d="regionBorderPath(city)"
                    fill="none"
                    stroke="#17251d"
                    stroke-width="2.5"
                    :stroke-dasharray="regionBorder(city.region)"
                />
            </g>
        </g>

        <template v-for="city in cities">
            <!-- South Africa cross-border spaces: render a small red pennant
                 above the city. Marks a single-occupancy space ($30 total cost). -->
            <g v-if="city.singleOccupancy" :key="city.name + '_flag'">
                <line
                    :x1="city.x + 12"
                    :y1="city.y - 12"
                    :x2="city.x + 12"
                    :y2="city.y - 32"
                    stroke="black"
                    stroke-width="1.5"
                />
                <polygon
                    :points="`${city.x + 12},${city.y - 32} ${city.x + 26},${city.y - 28} ${city.x + 12},${
                        city.y - 24
                    }`"
                    fill="red"
                    stroke="black"
                    stroke-width="1"
                />
                <title v-if="city.slotCosts && city.slotCosts.length == 1">
                    {{ city.name }} — border space (1 house, {{ city.slotCosts[0] }} Elektro plus the connection; not a
                    first city)
                </title>
                <title v-else>{{ city.name }} — cross-border space (1 house max, 30 Elektro total cost)</title>
            </g>
        </template>

        <template v-for="connection in drawnConnections">
            <!-- A link with a `via` control point (e.g. a ferry across open water) is
                 drawn as a curve so it does not run over the cities in between. -->
            <path
                v-if="connection.via"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_curve1'"
                :d="linkPath(connection)"
                fill="none"
                stroke-width="10"
                :stroke="linkOuter(connection)"
            />
            <path
                v-if="connection.via"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_curve2'"
                :d="linkPath(connection)"
                fill="none"
                stroke-width="9"
                :stroke="linkInner(connection)"
                :stroke-dasharray="linkDash(connection)"
            />
            <!-- Sea crossings: a light blue dashed line over a dark blue edge. Air links: pale dots over a dark edge. -->
            <line
                v-if="!connection.via"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_line1'"
                :x1="getX1(connection)"
                :y1="getY1(connection)"
                :x2="getX2(connection)"
                :y2="getY2(connection)"
                stroke-width="10"
                :stroke="linkOuter(connection)"
            />
            <line
                v-if="!connection.via"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_line2'"
                :x1="getX1(connection)"
                :y1="getY1(connection)"
                :x2="getX2(connection)"
                :y2="getY2(connection)"
                :stroke-width="connection.rail ? 4 : 9"
                :stroke="linkInner(connection)"
                :stroke-dasharray="linkDash(connection)"
            />
            <!-- Rail (Switzerland's Glacier Express): two red rails over a pale bed, crossed by red ties. -->
            <line
                v-if="!connection.via && connection.rail"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_ties'"
                :x1="getX1(connection)"
                :y1="getY1(connection)"
                :x2="getX2(connection)"
                :y2="getY2(connection)"
                stroke-width="16"
                :stroke="connection.railColor || RAIL"
                stroke-dasharray="3 9"
            />
        </template>
        <!-- Chile: connections closed until Step 3 (the gates), dashed orange over the gray line. -->
        <template v-for="gate in gates || []">
            <line
                :key="gate.nodes[0] + '_' + gate.nodes[1] + '_gate'"
                :x1="getX1(gate)"
                :y1="getY1(gate)"
                :x2="getX2(gate)"
                :y2="getY2(gate)"
                stroke-width="5"
                stroke="darkorange"
                stroke-dasharray="12 8"
            >
                <title>Closed until Step 3</title>
            </line>
        </template>

        <!-- Bremen-style node-weighted districts: clean labeled tiles (entry-cost
             number + 8/14/20 house slots), drawn AFTER the links so the gray lines
             sit behind. Gated on connectionCost; other maps keep circular nodes. -->
        <template v-for="city in cities">
            <g
                v-if="city.connectionCost != null && city.slotCosts && city.slotCosts.length >= 2"
                :key="city.name + '_tile'"
            >
                <rect
                    :class="[{ canClick: canBuild(city) || canPickRegion(city) }]"
                    :x="city.x - 23 * t"
                    :y="city.y - 23 * t"
                    :width="46 * t"
                    :height="46 * t"
                    :rx="7 * t"
                    fill="gray"
                    :stroke="city.region"
                    :stroke-width="4 * t"
                    :transform="`rotate(45, ${city.x}, ${city.y})`"
                    @click="onCityClick(city)"
                >
                    <title>{{ city.name }} — connect for {{ city.connectionCost }} (entry) + house</title>
                </rect>
                <!-- house slots laid out like the board: 8 top, 14 left, 20 right -->
                <template v-for="(sc, i) in city.slotCosts">
                    <rect
                        :key="city.name + '_slot' + i"
                        :x="city.x + nodeSlotPos(i).dx - 6.5 * t"
                        :y="city.y + nodeSlotPos(i).dy - 6.5 * t"
                        :width="13 * t"
                        :height="13 * t"
                        :rx="1 * t"
                        fill="gray"
                        stroke="black"
                        :stroke-width="1 * t"
                        :transform="`rotate(45, ${city.x + nodeSlotPos(i).dx}, ${city.y + nodeSlotPos(i).dy})`"
                    />
                    <text
                        :key="city.name + '_slotlbl' + i"
                        :x="city.x + nodeSlotPos(i).dx"
                        :y="city.y + nodeSlotPos(i).dy"
                        :font-size="10 * t"
                        text-anchor="middle"
                        dominant-baseline="central"
                        fill="black"
                        :transform="
                            mapRotation
                                ? `rotate(${-mapRotation}, ${city.x + nodeSlotPos(i).dx}, ${
                                      city.y + nodeSlotPos(i).dy
                                  })`
                                : undefined
                        "
                    >
                        {{ sc }}
                    </text>
                </template>
            </g>
        </template>

        <!-- Manhattan single-house spaces: one house per space at its printed price.
             Small, semi-transparent tile (no entry-cost circle — connection is a flat
             5 everywhere, stated in the rules) so the price reads cleanly and tiles
             never hide the board beneath when they overlap. -->
        <template v-for="city in cities">
            <g
                v-if="city.connectionCost != null && city.slotCosts && city.slotCosts.length === 1"
                :key="city.name + '_mtile'"
            >
                <rect
                    :class="[{ canClick: canBuild(city) }]"
                    :x="city.x - 13"
                    :y="city.y - 13"
                    width="26"
                    height="26"
                    rx="5"
                    :fill="isBlocked(city) ? '#555555' : 'white'"
                    :fill-opacity="isBlocked(city) ? 0.88 : 0.82"
                    stroke="black"
                    stroke-width="1.5"
                    @click="canBuild(city) && build(city)"
                >
                    <title>
                        {{ city.name }}<template v-if="isBlocked(city)"> — blocked for this player count (transit
                        only)</template ><template v-else-if="buildCostLabel(city)">{{ buildCostLabel(city) }}</template
                        ><template v-else> — build for {{ city.slotCosts[0] }} (+ flat 5 per transited space)</template>
                    </title>
                </rect>
                <text
                    :x="city.x"
                    :y="city.y"
                    font-size="17"
                    font-weight="bold"
                    text-anchor="middle"
                    dominant-baseline="central"
                    :fill="isBlocked(city) ? '#dddddd' : 'black'"
                >
                    {{ city.slotCosts[0] }}
                </text>
            </g>
        </template>

        <!-- SwitzerlandCustom: a snow-capped peak on each Alpine city (its owner's green plants get +1), drawn BEHIND
             the city so it never covers a house, peeking over the top of the ring. -->
        <template v-for="city in cities">
            <g
                v-if="city.alpine"
                :key="city.name + '_alpine'"
                pointer-events="none"
                :transform="`translate(${city.x}, ${city.y - 27}) scale(1.15)`"
            >
                <title>{{ city.name }}: Alpine city</title>
                <polygon
                    points="-12,9 0,-10 12,9"
                    fill="#6b5a4a"
                    stroke="white"
                    stroke-width="2"
                    stroke-linejoin="round"
                />
                <polygon points="-4.6,-2.3 0,-10 4.6,-2.3 2,-4 0,-1.5 -2,-4" fill="white" />
            </g>
        </template>

        <!-- ParisCustom: a small gold crown on Versailles, drawn BEHIND the city, peeking over the top of the ring. -->
        <template v-for="city in cities">
            <g
                v-if="city.crown"
                :key="city.name + '_crown'"
                pointer-events="none"
                :transform="`translate(${city.x}, ${city.y - 28}) scale(1.15)`"
            >
                <title>{{ city.name }}</title>
                <polygon
                    points="-12,8 -12,-6 -6,1 0,-10 6,1 12,-6 12,8"
                    fill="#d4a72c"
                    stroke="#6b4e0e"
                    stroke-width="1.6"
                    stroke-linejoin="round"
                />
                <circle cx="0" cy="-10" r="2.2" fill="#fff3c4" stroke="#6b4e0e" stroke-width="1" />
                <circle cx="-12" cy="-6" r="1.8" fill="#fff3c4" stroke="#6b4e0e" stroke-width="1" />
                <circle cx="12" cy="-6" r="1.8" fill="#fff3c4" stroke="#6b4e0e" stroke-width="1" />
            </g>
        </template>

        <!-- ParisCustom (la grève): each staffed place shows its plant number. On strike this round = red ring and
             tag (no new houses; still transitable); on notice for next round = amber. -->
        <template v-for="city in cities">
            <g v-if="city.strike !== undefined" :key="city.name + '_strike'" pointer-events="none">
                <title>{{ strikeTitle(city) }}</title>
                <circle
                    v-if="strikeState(city)"
                    :cx="city.x"
                    :cy="city.y"
                    r="31"
                    fill="none"
                    :stroke="strikeState(city) === 'strike' ? '#c0392b' : '#e8a33d'"
                    stroke-width="4"
                    stroke-dasharray="7 4"
                />
                <rect
                    :x="city.x + 13"
                    :y="city.y + 11"
                    width="22"
                    height="15"
                    rx="4"
                    :fill="
                        strikeState(city) === 'strike'
                            ? '#c0392b'
                            : strikeState(city) === 'notice'
                            ? '#e8a33d'
                            : '#fffdf5'
                    "
                    stroke="#3b2a05"
                    stroke-width="1"
                />
                <text
                    :x="city.x + 24"
                    :y="city.y + 18.5"
                    text-anchor="middle"
                    dominant-baseline="central"
                    style="font-size: 11px; font-weight: bold"
                    :fill="strikeState(city) ? 'white' : '#3b2a05'"
                >
                    {{ city.strike }}
                </text>
            </g>
        </template>

        <template v-for="city in cities">
            <circle
                v-if="city.connectionCost == null"
                :key="city.name + '_circle2'"
                :data-tutorial="city.name === tutorialCity ? 'destination' : undefined"
                :class="[{ canClick: canBuild(city) || canPickRegion(city) }]"
                r="20"
                :cx="city.x"
                :cy="city.y"
                fill="gray"
                @click="onCityClick(city)"
            >
                <title>{{ city.name }}</title>
            </circle>
        </template>

        <template v-for="connection in drawnConnections">
            <circle
                v-if="connection.cost > 0"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_border'"
                stroke="black"
                :r="10 + (connection.cost * 10) / 28"
                :cx="linkMidX(connection)"
                :cy="linkMidY(connection)"
                :fill="connection.cost > 15 ? 'gold' : connection.cost > 10 ? 'lightgray' : 'tan'"
            />
            <circle
                v-if="connection.cost > 0"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_circle'"
                :r="6 + (connection.cost * 10) / 28"
                :cx="linkMidX(connection)"
                :cy="linkMidY(connection)"
                fill="gray"
                stroke="black"
            />
            <text
                v-if="connection.cost > 0"
                :key="connection.nodes[0] + '_' + connection.nodes[1] + '_text'"
                text-anchor="middle"
                :style="`font-size: ${12 + (connection.cost * 6) / 28}px`"
                fill="black"
                :x="linkMidX(connection)"
                :y="linkMidY(connection)"
                :transform="
                    mapRotation
                        ? `rotate(${-mapRotation}, ${linkMidX(connection)}, ${linkMidY(connection)})`
                        : undefined
                "
            >
                {{ connection.cost }}
            </text>
        </template>
        <!-- House-price key: one row per region in play, in its ring colour. -->
        <g
            v-if="houseLegend && houseLegendRows.length"
            class="house-legend"
            :transform="`translate(${houseLegend.position[0]}, ${houseLegend.position[1]})`"
        >
            <rect
                x="0"
                y="0"
                width="350"
                :height="50 + houseLegendRows.length * 34"
                rx="10"
                fill="#fffbe9"
                fill-opacity="0.92"
                stroke="#333"
                stroke-width="2"
            />
            <text x="16" y="34" style="font-size: 22px; font-weight: bold" fill="black">House prices</text>
            <g
                v-for="(row, i) in houseLegendRows"
                :key="'legend_' + row.region"
                :transform="`translate(0, ${50 + i * 34})`"
            >
                <circle cx="28" cy="12" r="11" fill="gray" :stroke="row.region" stroke-width="5" />
                <text x="50" y="19" style="font-size: 19px" fill="black">{{ row.name }}</text>
                <text x="334" y="19" text-anchor="end" style="font-size: 19px; font-weight: bold" fill="black">
                    {{ row.costs }}
                </text>
            </g>
        </g>

        <template v-for="gate in gates || []">
            <g :key="gate.nodes[0] + '_' + gate.nodes[1] + '_s3'" :transform="gateMarker(gate)">
                <rect
                    x="-15"
                    y="-15"
                    width="30"
                    height="30"
                    rx="4"
                    fill="darkorange"
                    stroke="black"
                    stroke-width="1.5"
                    transform="rotate(45)"
                />
                <text
                    text-anchor="middle"
                    dominant-baseline="central"
                    style="font-size: 14px; font-weight: bold"
                    fill="black"
                    >S3</text
                >
                <title>Closed until Step 3</title>
            </g>
        </template>
        <template v-for="house in houses">
            <House
                :key="house.id"
                :pieceId="house.id"
                :targetState="{ x: house.x, y: house.y }"
                :owner="house.owner"
                :ownerName="house.ownerName"
                :color="house.color"
                :scale="house.scale"
            />
        </template>

        <!-- Bremen entry-cost number, on top so it stays readable over houses -->
        <template v-for="city in cities">
            <g
                v-if="city.connectionCost != null && city.slotCosts && city.slotCosts.length >= 2"
                :key="city.name + '_cc'"
            >
                <circle
                    :cx="city.x"
                    :cy="city.y + 15 * t"
                    :r="11 * t"
                    fill="goldenrod"
                    stroke="darkgoldenrod"
                    :stroke-width="2 * t"
                />
                <circle
                    :cx="city.x"
                    :cy="city.y + 15 * t"
                    :r="7.5 * t"
                    fill="gray"
                    stroke="darkgoldenrod"
                    :stroke-width="1 * t"
                />
                <text
                    :x="city.x"
                    :y="city.y + 15 * t"
                    :font-size="11 * t"
                    font-weight="bold"
                    text-anchor="middle"
                    dominant-baseline="central"
                    fill="black"
                    :transform="mapRotation ? `rotate(${-mapRotation}, ${city.x}, ${city.y + 15 * t})` : undefined"
                >
                    {{ city.connectionCost }}
                </text>
            </g>
        </template>

        <template v-for="city in cities">
            <!-- [10,15] city: X at bottom-right -->
            <template v-if="city.slotCosts && city.slotCosts.length === 2 && city.slotCosts[0] === 10">
                <line
                    :key="city.name + '_x1'"
                    :x1="city.x + 10"
                    :y1="city.y + 10"
                    :x2="city.x + 19"
                    :y2="city.y + 19"
                    stroke="black"
                    stroke-width="3"
                    stroke-linecap="round"
                />
                <line
                    :key="city.name + '_x2'"
                    :x1="city.x + 19"
                    :y1="city.y + 10"
                    :x2="city.x + 10"
                    :y2="city.y + 19"
                    stroke="black"
                    stroke-width="3"
                    stroke-linecap="round"
                />
            </template>
            <!-- [10,10,20] city: "10" label at bottom-left (two 10-Elektro slots) -->
            <text
                v-if="
                    city.slotCosts &&
                    city.slotCosts.length === 3 &&
                    city.slotCosts[0] === 10 &&
                    city.slotCosts[1] === 10
                "
                :key="city.name + '_10label'"
                :x="city.x - 20"
                :y="city.y + 19"
                font-size="17"
                font-weight="bold"
                fill="black"
                text-anchor="middle"
                :transform="mapRotation ? `rotate(${-mapRotation}, ${city.x - 20}, ${city.y + 19})` : undefined"
                >10</text
            >
            <!-- [15,20] city: X at top-middle -->
            <template v-if="city.slotCosts && city.slotCosts.length === 2 && city.slotCosts[0] === 15">
                <line
                    :key="city.name + '_x1'"
                    :x1="city.x - 5"
                    :y1="city.y - 21"
                    :x2="city.x + 5"
                    :y2="city.y - 11"
                    stroke="black"
                    stroke-width="3"
                    stroke-linecap="round"
                />
                <line
                    :key="city.name + '_x2'"
                    :x1="city.x + 5"
                    :y1="city.y - 21"
                    :x2="city.x - 5"
                    :y2="city.y - 11"
                    stroke="black"
                    stroke-width="3"
                    stroke-linecap="round"
                />
            </template>
        </template>

        <template>
            <template v-for="city in cities">
                <!-- Bremen's tiles carry numbers inside, so they're outlined around the
                     outside of the diamond instead of ringed across it. -->
                <rect
                    v-if="canBuild(city) && isNodeTile(city)"
                    :key="city.name + '_tileHelp'"
                    class="canClick"
                    v-bind="tileOutline(city)"
                    fill="none"
                    stroke="blue"
                    stroke-width="4px"
                />
                <circle
                    v-else-if="canBuild(city)"
                    :key="city.name + '_circleHelp'"
                    :class="[{ canClick: canBuild(city) }]"
                    r="18"
                    :cx="city.x"
                    :cy="city.y"
                    fill="none"
                    stroke="blue"
                    stroke-width="4px"
                />
            </template>
        </template>

        <!-- chooseRegions draft: outline every city in a pickable region so the
             current player can see and click the regions they may draft. Shown
             regardless of the help preference since the draft can't proceed
             without it. -->
        <template v-for="city in cities">
            <rect
                v-if="canPickRegion(city) && isNodeTile(city)"
                :key="city.name + '_pickRegionTile'"
                class="canClick"
                v-bind="tileOutline(city)"
                fill="none"
                stroke="gold"
                stroke-width="5px"
                @click="onCityClick(city)"
            />
            <circle
                v-else-if="canPickRegion(city)"
                :key="city.name + '_pickRegion'"
                class="canClick"
                r="18"
                :cx="city.x"
                :cy="city.y"
                fill="none"
                stroke="gold"
                stroke-width="5px"
                @click="onCityClick(city)"
            />
        </template>

        <!-- City tap targets, drawn LAST so they sit above the houses already built
             there. Houses are painted after the city's own circle, and SVG hit-testing
             takes the topmost element — so once a city held houses the active player
             could only pick at the gray slivers between them (eric-hu, #125).

             The radius reaches out to the printed region ring, which is what the eye
             reads as the edge of the city, but never past half the distance to the
             nearest city: the maps disagree enormously about spacing (Bremen's closest
             pair is 90.8 apart, South Africa's Johannesburg N/S is 21), so the limit
             has to be measured rather than picked.

             Only rendered while the city can actually be acted on, so houses keep
             their own tooltips the rest of the time. -->
        <template v-for="city in cities">
            <circle
                v-if="city.connectionCost == null && (canBuild(city) || canPickRegion(city))"
                :key="city.name + '_tap'"
                class="canClick"
                :r="tapRadius(city)"
                :cx="city.x"
                :cy="city.y"
                fill="none"
                pointer-events="all"
                @click="onCityClick(city)"
            >
                <title>{{ city.name }}{{ buildCostLabel(city) }}</title>
            </circle>
            <!-- Node-weighted tiles (Bremen) get the same treatment at the tile's own
                 size — their houses sit in slots inside the diamond. Manhattan's spaces
                 hold one house each, so a built space is never buildable again and needs
                 no overlay. -->
            <rect
                v-if="isNodeTile(city) && (canBuild(city) || canPickRegion(city))"
                :key="city.name + '_tapTile'"
                class="canClick"
                :x="city.x - 23 * t"
                :y="city.y - 23 * t"
                :width="46 * t"
                :height="46 * t"
                :rx="7 * t"
                fill="none"
                pointer-events="all"
                :transform="`rotate(45, ${city.x}, ${city.y})`"
                @click="onCityClick(city)"
            >
                <title>{{ city.name }}{{ buildCostLabel(city) }}</title>
            </rect>
        </template>

        <!-- Regions where nuclear plants are banned: a nuclear-plant tile under a red
             prohibition sign (ring + diagonal bar), matching the marker printed on
             the physical board. -->
        <g
            v-for="marker in noUraniumMarkers"
            :key="'noUranium_' + marker.region"
            :transform="`translate(${marker.x}, ${marker.y})`"
        >
            <!-- nuclear plant tile: dark card with the red uranium barrel glyph -->
            <rect x="-15" y="-11" width="30" height="22" rx="3" fill="#4a4a4a" stroke="black" stroke-width="1.5" />
            <g transform="translate(-9, -7) scale(1.2)">
                <path d="M1,2 l4,-2 l6,0 l4,2 l0,11 l-4,2 l-6,0 l-4,-2Z" fill="#ef3b3b" />
            </g>
            <!-- prohibition sign over it, tinted with the region's own colour -->
            <circle cx="0" cy="0" r="20" fill="none" :stroke="marker.region" stroke-width="4.5" />
            <line
                x1="-14.1"
                y1="-14.1"
                x2="14.1"
                y2="14.1"
                :stroke="marker.region"
                stroke-width="4.5"
                stroke-linecap="round"
            />
        </g>
        <g v-if="guidedCity" pointer-events="none">
            <circle :cx="guidedCity.x" :cy="guidedCity.y" r="29" fill="none" stroke="#a96600" stroke-width="4" />
            <text
                :x="guidedCity.x"
                :y="guidedCity.y - 37"
                text-anchor="middle"
                fill="#233745"
                stroke="#fffef5"
                stroke-width="6"
                paint-order="stroke"
                font-size="19"
                font-weight="600"
                v-text="guidedCity.name"
            />
        </g>
    </g>
</template>

<script lang="ts">
import type { GameState } from 'powergrid-engine';
import { Vue, Component, Prop, Inject } from 'vue-property-decorator';
import { House } from '../pieces';
import { Piece, Preferences } from '../../types/ui-data';
import { City, Connection, Polygon } from 'powergrid-engine/src/maps';

/** The gray disc a city is drawn as, and the tap target it has always had. */
const CITY_RADIUS = 20;
/** The coloured region ring drawn around that disc — the city's visible edge. */
const CITY_RING_RADIUS = 25;
/**
 * Bremen district tiles were drawn at 46 units with 10–11 unit labels. Every part of
 * the tile (diamond, house slots, slot numbers, entry-cost coin, houses) scales by
 * this one factor so the pieces keep their relative places (Amy, 2026-10).
 */
const TILE_SCALE = 1.3;

@Component({
    components: {
        House,
    },
})
export default class Map extends Vue {
    @Prop() tutorialCity?: string;
    get guidedCity() { return this.cities?.find((city) => city.name === this.tutorialCity); }
    @Prop() polygons?: Polygon[];
    @Prop() cities?: City[];
    @Prop() connections?: Connection[];
    // Chile: connections closed until Step 3, drawn with their cost and an S3 marker.
    @Prop() gates?: Connection[];
    get drawnConnections(): Connection[] {
        return [...(this.connections ?? []), ...(this.gates ?? [])];
    }
    // The S3 marker sits beside the gate's cost badge, on the upper side of the line.
    gateMarker(gate: Connection): string {
        const [x1, y1, x2, y2] = [this.getX1(gate), this.getY1(gate), this.getX2(gate), this.getY2(gate)];
        const len = Math.hypot(x2 - x1, y2 - y1) || 1;
        let [nx, ny] = [(y2 - y1) / len, -(x2 - x1) / len];
        if (ny > 0) [nx, ny] = [-nx, -ny];
        return `translate(${(x1 + x2) / 2 + nx * 42}, ${(y1 + y2) / 2 + ny * 42})`;
    }
    @Prop() playerColors?: string[];
    @Prop() buildableCities?: string[];
    // #148: what each of those cities would cost this player, from available-moves.
    @Prop() buildPrices?: Record<string, { price?: number; jumpPrice?: number }>;
    // Manhattan: spaces blocked for this player count — transitable but never buildable.
    @Prop() blockedCities?: string[];
    @Prop() strikes?: string[];
    @Prop() strikeNotice?: string[];
    // chooseRegions draft: region names the current player may pick this turn.
    @Prop() pickableRegions?: string[];
    // Regions where nuclear plants are banned; each gets a struck-through marker.
    @Prop() noUraniumRegions?: string[];
    // Maps whose house prices differ by region (e.g. HawaiiCustom): a small key on the board.
    @Prop() houseLegend?: { position: [number, number]; names: Record<string, string> };
    @Prop() devBackdrop?: { src: string; width: number; height: number; opacity?: number };
    @Prop({ default: 0 }) mapRotation!: number;

    @Inject() preferences!: Preferences;

    houses: Piece[] = [];
    /** Node-weighted tile scale, exposed to the template. */
    t = TILE_SCALE;

    get regionBorderCities() {
        return (this.cities || []).filter(city => city.connectionCost == null || (city.slotCosts && city.slotCosts.length >= 2));
    }

    regionBorderPath(city: City) {
        return city.connectionCost == null
            ? 'M25 0a25 25 0 1 1 -50 0a25 25 0 1 1 50 0Z'
            : 'M-16 -27H16Q27 -27 27 -16V16Q27 27 16 27H-16Q-27 27 -27 16V-16Q-27 -27 -16 -27Z';
    }

    regionBorder(region: string) {
        // Keep each region's pattern stable when the draft removes other regions.
        return ({
            blue: '4 4',
            brown: '2 3 2 3 10 4',
            cyan: '18 6',
            green: '2 5',
            orange: '18 4 4 4',
            pink: '8 3 2 3 2 3',
            purple: '12 4 2 4',
            red: '8 5',
            yellow: 'none',
        } as Record<string, string>)[region] || 'none';
    }

    createPieces(gameState: GameState) {
        this.houses = [];
        gameState.players.forEach((player, pi) => {
            player.cities.forEach((cityPiece) => {
                const city = gameState.map.cities.find((city) => city.name == cityPiece.name)!;
                let offsetX, offsetY;
                let pieceScale: number | undefined;
                const isNodeWeighted = city.connectionCost != null;
                // Manhattan = a node-weighted map with exactly one house per space.
                const isManhattan = isNodeWeighted && city.slotCosts?.length === 1;
                const is1520 = city.slotCosts?.length === 2 && city.slotCosts[0] === 15;
                if (isManhattan) {
                    // One house per space, enlarged and centered so the house silhouette
                    // slightly overflows the (smaller) price tile and covers it — no white
                    // corners showing. The House shape's bbox center is ~(199, 230) in its
                    // own units, so at scale S it centers on the space when offset -199S/-230S.
                    pieceScale = 0.085;
                    offsetX = -199 * pieceScale;
                    offsetY = -230 * pieceScale;
                } else if (isNodeWeighted) {
                    // Bremen tiles: 8 top, 14 left, 20 right — matches the board layout.
                    // The House piece is anchored top-left (~14×16 after its scale), so
                    // offset by half its size to center it on the slot.
                    const slot = this.nodeSlotPos(cityPiece.position);
                    pieceScale = 0.035 * TILE_SCALE;
                    offsetX = slot.dx - 7 * TILE_SCALE;
                    offsetY = slot.dy - 8 * TILE_SCALE;
                } else if (is1520) {
                    // [15,20] city: slot 0 (cost 15) → bottom-left, slot 1 (cost 20) → bottom-right
                    if (cityPiece.position == 0) {
                        offsetX = -15;
                        offsetY = -4;
                    } else {
                        offsetX = 1;
                        offsetY = -4;
                    }
                } else if (cityPiece.position == 0) {
                    offsetX = -6;
                    offsetY = -18;
                } else if (cityPiece.position == 1) {
                    offsetX = -15;
                    offsetY = -4;
                } else {
                    offsetX = 1;
                    offsetY = -4;
                }

                this.houses.push({
                    id: pi + '_' + cityPiece.name,
                    x: city.x + offsetX,
                    y: city.y + offsetY,
                    color: this.playerColors![pi],
                    owner: pi,
                    ownerName: player.name,
                    scale: pieceScale,
                });
            });
        });
    }

    getX1(connection) {
        const city = this.cities!.find((city) => city.name == connection.nodes[0])!;
        return city.x;
    }

    getY1(connection) {
        const city = this.cities!.find((city) => city.name == connection.nodes[0])!;
        return city.y;
    }

    getX2(connection) {
        const city = this.cities!.find((city) => city.name == connection.nodes[1])!;
        return city.x;
    }

    getY2(connection) {
        const city = this.cities!.find((city) => city.name == connection.nodes[1])!;
        return city.y;
    }

    // One legend row per named region that has cities on the board, with its house prices.
    get houseLegendRows(): { region: string; name: string; costs: string }[] {
        if (!this.houseLegend) return [];
        const rows: { region: string; name: string; costs: string }[] = [];
        for (const [region, name] of Object.entries(this.houseLegend.names)) {
            const city = (this.cities ?? []).find((c) => c.region === region);
            if (!city) continue;
            rows.push({ region, name, costs: (city.slotCosts ?? [10, 15, 20]).join(' · ') });
        }
        return rows;
    }

    // Sea-crossing colours: light blue dashes over a dark blue edge.
    readonly SEA_OUTER = '#1d4e89';
    readonly SEA_INNER = '#8fd3ff';
    readonly SEA_DASH = '16 9';
    readonly AIR_OUTER = '#3c3c3c';
    readonly AIR_INNER = '#e6e6e6';
    readonly AIR_DASH = '5 9';

    readonly RAIL = '#c8102e';
    readonly RAIL_BED = '#f3ead6';

    linkOuter(c: Connection) {
        return c.sea ? this.SEA_OUTER : c.air ? this.AIR_OUTER : c.rail ? c.railColor || this.RAIL : 'black';
    }

    linkInner(c: Connection) {
        return c.sea ? this.SEA_INNER : c.air ? this.AIR_INNER : c.rail ? this.RAIL_BED : 'gray';
    }

    linkDash(c: Connection) {
        return c.sea ? this.SEA_DASH : c.air ? this.AIR_DASH : undefined;
    }

    // Quadratic curve from one end to the other, bending toward `via`.
    linkPath(connection) {
        const [vx, vy] = connection.via;
        return `M ${this.getX1(connection)} ${this.getY1(connection)} Q ${vx} ${vy} ${this.getX2(connection)} ${this.getY2(connection)}`;
    }

    // Where the cost badge sits: the link's midpoint, or the curve's midpoint (t = 0.5).
    linkMidX(connection) {
        const a = this.getX1(connection), b = this.getX2(connection);
        return connection.via ? 0.25 * a + 0.5 * connection.via[0] + 0.25 * b : (a + b) / 2;
    }

    linkMidY(connection) {
        const a = this.getY1(connection), b = this.getY2(connection);
        return connection.via ? 0.25 * a + 0.5 * connection.via[1] + 0.25 * b : (a + b) / 2;
    }

    nodeSlotPos(i: number) {
        // House slots laid out like the printed board: 0 = 8 (top), 1 = 14 (left), 2 = 20 (right).
        const d = 15 * TILE_SCALE;
        if (i === 0) return { dx: 0, dy: -d };
        if (i === 1) return { dx: -d, dy: 0 };
        return { dx: d, dy: 0 };
    }

    // One "no nuclear" marker per banned region. Placed at the most open spot
    // inside the region — the point (within the region's own area) that is farthest
    // from every city and every connection cost-label — so the marker never covers a
    // city node or a connection cost. Uses the already-adjusted city coordinates, so
    // it needs no knowledge of the map's adjustRatio.
    get noUraniumMarkers(): { region: string; x: number; y: number }[] {
        if (!this.noUraniumRegions || !this.cities || this.cities.length === 0) return [];
        const cities = this.cities;

        // Obstacles the marker must avoid: city centres and connection cost labels
        // (drawn at each connection's midpoint).
        const obstacles = cities.map((c) => ({ x: c.x, y: c.y }));
        for (const con of this.connections ?? []) {
            if (!con.cost || con.cost <= 0) continue;
            const a = cities.find((c) => c.name === con.nodes[0]);
            const b = cities.find((c) => c.name === con.nodes[1]);
            if (a && b) obstacles.push({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
        }

        const nearestDist = (x: number, y: number, pts: { x: number; y: number }[]) => {
            let min = Infinity;
            for (const p of pts) {
                const d = Math.hypot(p.x - x, p.y - y);
                if (d < min) min = d;
            }
            return min;
        };

        const markers: { region: string; x: number; y: number }[] = [];
        for (const region of this.noUraniumRegions) {
            const regionCities = cities.filter((c) => c.region === region);
            if (regionCities.length === 0) continue;

            const xs = regionCities.map((c) => c.x);
            const ys = regionCities.map((c) => c.y);
            const centroid = { x: xs.reduce((s, v) => s + v, 0) / xs.length, y: ys.reduce((s, v) => s + v, 0) / ys.length };

            // Scan a grid over the region's bounding box for points that fall inside
            // this region (nearest city belongs to it). Among those with enough
            // clearance to not cover an obstacle, prefer the one closest to the
            // region centre so the marker stays central rather than drifting to an
            // empty edge. Fall back to the most open point if none clear the bar.
            const MIN_CLEARANCE = 44; // marker radius (~22) + obstacle radius (~20) + gap
            let central: { x: number; y: number; distToCentroid: number } | undefined;
            let openest: { x: number; y: number; clearance: number } | undefined;
            const step = 10;
            for (let x = Math.min(...xs); x <= Math.max(...xs); x += step) {
                for (let y = Math.min(...ys); y <= Math.max(...ys); y += step) {
                    let nearestCity = regionCities[0];
                    let nd = Infinity;
                    for (const c of cities) {
                        const d = Math.hypot(c.x - x, c.y - y);
                        if (d < nd) {
                            nd = d;
                            nearestCity = c;
                        }
                    }
                    if (nearestCity.region !== region) continue;

                    const clearance = nearestDist(x, y, obstacles);
                    if (!openest || clearance > openest.clearance) openest = { x, y, clearance };

                    if (clearance >= MIN_CLEARANCE) {
                        const distToCentroid = Math.hypot(x - centroid.x, y - centroid.y);
                        if (!central || distToCentroid < central.distToCentroid) central = { x, y, distToCentroid };
                    }
                }
            }

            const chosen = central ?? openest;
            markers.push({ region, x: chosen ? chosen.x : centroid.x, y: chosen ? chosen.y : centroid.y });
        }
        return markers;
    }

    /**
     * Distance from each city to its nearest neighbour. Cached as a computed so the
     * O(n^2) sweep runs once per board rather than once per tap target; n is at most
     * a few dozen cities.
     */
    get nearestCityDistance(): Record<string, number> {
        const out: Record<string, number> = {};
        const cities = this.cities ?? [];
        for (const a of cities) {
            let min = Infinity;
            for (const b of cities) {
                if (b === a) continue;
                const d = Math.hypot(b.x - a.x, b.y - a.y);
                if (d < min) min = d;
            }
            out[a.name] = min;
        }
        return out;
    }

    /**
     * How far a city's tap target reaches. Out to the region ring where there is room
     * for it, but never more than halfway to the next city — on the tight maps two
     * targets would otherwise overlap and whichever is drawn later would swallow both
     * cities' taps. Never smaller than the disc it has always been.
     */
    tapRadius(city: City): number {
        const halfWayToNeighbour = (this.nearestCityDistance[city.name] ?? Infinity) / 2;
        return Math.max(CITY_RADIUS, Math.min(CITY_RING_RADIUS, halfWayToNeighbour));
    }

    /** A Bremen-style node-weighted district: a diamond tile with several house slots. */
    isNodeTile(city: City) {
        return city.connectionCost != null && !!city.slotCosts && city.slotCosts.length >= 2;
    }

    /** A diamond just outside a district tile's own region-coloured border. */
    tileOutline(city: City) {
        const half = 23 * this.t + 6;
        return {
            x: city.x - half,
            y: city.y - half,
            width: 2 * half,
            height: 2 * half,
            rx: 7 * this.t + 4,
            transform: `rotate(45, ${city.x}, ${city.y})`,
        };
    }

    canBuild(city: City) {
        return !!this.buildableCities!.find((cityName) => cityName == city.name);
    }

    /**
     * The " — build for N" tail appended to a buildable city's tooltip (#148).
     *
     * coyotte508 asked for this because in Step 3 the cost varies city by city with how
     * many players are already there, and the board alone does not say what YOU would
     * pay. It is a tooltip rather than a printed label on purpose: measured across every
     * recharged map, a Step-3 build turn offers a median 26–52% of the cities in play
     * and up to all of them, so labelling each one would bury the board it is meant to
     * explain — and there is nowhere to put such a label in portrait.
     *
     * Empty while the city is only region-pickable, so the draft tooltip is untouched.
     */
    buildCostLabel(city: City): string {
        const entry = this.buildPrices && this.buildPrices[city.name];
        if (!entry) return '';

        if (entry.price != null && entry.jumpPrice != null) {
            return ` — build for ${entry.price}, or ${entry.jumpPrice} using your free jump`;
        }
        if (entry.price != null) {
            return ` — build for ${entry.price}`;
        }
        if (entry.jumpPrice != null) {
            return ` — build for ${entry.jumpPrice}, using your free jump`;
        }
        return '';
    }

    isBlocked(city: City) {
        return !!this.blockedCities && this.blockedCities.includes(city.name);
    }

    /** ParisCustom (la grève): 'strike' this round, 'notice' for next round, or undefined. */
    strikeState(city: City): 'strike' | 'notice' | undefined {
        if (this.strikes?.includes(city.name)) return 'strike';
        if (this.strikeNotice?.includes(city.name)) return 'notice';
        return undefined;
    }

    strikeTitle(city: City) {
        const state = this.strikeState(city);
        return state === 'strike'
            ? `${city.name}: on strike this round — no new houses (you can still pass through)`
            : state === 'notice'
            ? `${city.name}: strike notice — on strike next round`
            : `${city.name}: strikes when power plant ${city.strike} is drawn`;
    }

    build(city: City) {
        this.$emit('build', city);
    }

    canPickRegion(city: City) {
        return !!this.pickableRegions && this.pickableRegions.includes(city.region);
    }

    pickRegion(city: City) {
        this.$emit('pickRegion', city.region);
    }

    // During the region draft a city click picks its region; otherwise it builds.
    onCityClick(city: City) {
        if (this.canBuild(city)) {
            this.build(city);
        } else if (this.canPickRegion(city)) {
            this.pickRegion(city);
        }
    }

    onPickCoord(e: MouseEvent) {
        if (!this.devBackdrop) return;
        const g = e.currentTarget as SVGGElement;
        const ctm = g.getScreenCTM();
        if (!ctm) return;
        const pt = new DOMPoint(e.clientX, e.clientY).matrixTransform(ctm.inverse());
        // eslint-disable-next-line no-console
        console.log(`{ name: Cities.TODO, region: Regions.TODO, x: ${Math.round(pt.x)}, y: ${Math.round(pt.y)} },`);
    }
}
</script>
