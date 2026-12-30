<template>
    <div :class="['game', { stacked: stacked }]">
        <div class="planner-header" :class="{ planning: hasPlanPanel }">
            <div class="statusBar">
                <span class="status-message" :title="getStatusMessage()">{{ getStatusMessage() }}</span>
                <div
                    v-if="stepCardNotice"
                    class="step-card-notice"
                    data-step-card-notice
                    role="status"
                    :style="
                        stepCardNoticeAt && { left: `${stepCardNoticeAt.left}px`, top: `${stepCardNoticeAt.top}px` }
                    "
                    @click="stepCardNotice = null"
                >
                    {{ stepCardNotice }}
                </div>
            </div>
            <RoundPlanner
                v-if="!tutorialMove && !paused && hasPlanPanel"
                :plan="roundPlan"
                :queue="myPhaseQueue"
                :queueable="canQueueRound"
                :plays-now="planPlaysNow"
                :queue-hint="queueHint"
                :pending="!!pendingPlanId"
                :error="planningError"
                :live-changed="planningChanged"
                :fuel-phase="fuelPhase"
                :fuel-planned="fuelPlanned"
                :fuel-cost="fuelCost"
                :fuel-cap="currentFuelCap"
                @queue="submitRoundPlan"
                @cancel="cancelPhasePlan"
                @fuel="planFuelTarget"
                @fuel-cap="fuelCap = $event"
            />
        </div>
        <svg
            v-if="G"
            id="scene"
            :class="{ stacked: stacked, 'laid-out': desktopHeight !== null }"
            :viewBox="sceneViewBox"
            :style="{ width: '100%', aspectRatio: sceneViewBox.split(' ').slice(2).join(' / ') }"
            preserveAspectRatio="xMidYMin meet"
            @wheel="onSceneWheel"
            @pointerdown="onScenePointerDown"
            @touchstart="onSceneTouchStart"
            @touchmove="onSceneTouchMove"
            @touchend="onSceneTouchEnd"
            @touchcancel="onSceneTouchEnd"
        >
            <rect class="board-surface" width="100%" height="100%" x="0" y="0" :fill="boardSurface" />
            <HouseSkinDefs
                :preferences="preferences"
                :colors="playerColors"
                :previewColor="housePickerOpen && canPickHouseLook ? playerColors[player] : undefined"
            />
            <defs>
                <clipPath :id="geographyClipId" clipPathUnits="userSpaceOnUse">
                    <rect x="0" y="0" :width="sceneViewBox.split(' ')[2]" :height="sceneViewBox.split(' ')[3]" />
                </clipPath>
            </defs>

            <!-- Geography and faded regions stay outside the measured map and
                 behind every game component. Toggling them never changes the
                 playable network's bounds, scale or position. -->
            <g data-geography-layer :clip-path="`url(#${geographyClipId})`" pointer-events="none" aria-hidden="true">
                <!-- The player's map zoom is applied outside the fitted slot transform. -->
                <g :transform="[mapZoomT, slotT('map')].filter(Boolean).join(' ') || undefined">
                    <g :transform="mapTransform">
                        <GeographicBackground
                            :map="G.map"
                            :bounds="geographyBounds"
                            :full-board="true"
                            @availability="geographyReady = $event"
                            :appearance="preferences.geographicBackground || 'terrain'"
                        />
                        <g
                            v-if="preferences.showUnselectedRegions !== false"
                            data-unselected-regions
                            pointer-events="none"
                            opacity="0.3"
                        >
                            <line
                                v-for="(link, i) in unselectedNetwork.links"
                                :key="'inactive-link-' + i"
                                :x1="link.from.x"
                                :y1="link.from.y"
                                :x2="link.to.x"
                                :y2="link.to.y"
                                stroke="#59675c"
                                stroke-width="7"
                            />
                            <g v-for="city in unselectedNetwork.cities" :key="'inactive-' + city.name">
                                <circle
                                    v-if="city.connectionCost == null"
                                    :cx="city.x"
                                    :cy="city.y"
                                    r="23"
                                    fill="#b5beb1"
                                    :stroke="city.region"
                                    stroke-width="5"
                                />
                                <rect
                                    v-else
                                    :x="city.x - 20"
                                    :y="city.y - 20"
                                    width="40"
                                    height="40"
                                    rx="5"
                                    :transform="`rotate(45, ${city.x}, ${city.y})`"
                                    fill="#b5beb1"
                                    :stroke="city.region"
                                    stroke-width="4"
                                />
                            </g>
                        </g>
                    </g>
                </g>
            </g>

            <g ref="slotPlayerOrder" data-board-slot="playerOrder" :transform="slotT('playerOrder')">
                <PlayerOrder
                    ref="playerOrder"
                    :transform="`translate(${G.map.playerOrderPosition[0]}, ${G.map.playerOrderPosition[1]})`"
                    :playerColors="playerColors"
                />
            </g>

            <g ref="slotCityCount" data-board-slot="cityCount" :transform="slotT('cityCount')">
                <CityCount
                    ref="cityCount"
                    :transform="`translate(${G.map.cityCountPosition[0]}, ${G.map.cityCountPosition[1]})`"
                    :playerColors="playerColors"
                    :paymentTable="G.paymentTable"
                    :poweredCities="poweringCount"
                    :powerCapacity="buildingPowerCapacity"
                    :ownedCities="poweringPlayer ? poweringPlayer.cities.length : undefined"
                    :poweringIncome="poweringIncome"
                    :compact="stacked"
                    :citiesToEndGame="G.citiesToEndGame"
                    :citiesToStep2="
                        G.map.name === 'Manhattan' || G.map.name === 'Middle East' ? undefined : G.citiesToStep2
                    "
                />
            </g>

            <!-- The power-plant draw pile. Authored at the market's own origin so
                 the landscape board is unchanged, but kept as a separate group so
                 the portrait layout can move it off the market's row. -->
            <g
                ref="slotPowerPlantDeck"
                data-board-slot="powerPlantDeck"
                :transform="
                    slotT('powerPlantDeck') ||
                    `translate(${G.map.powerPlantMarketPosition[0]}, ${G.map.powerPlantMarketPosition[1]})`
                "
            >
                <!-- Reserve breathing room around the pile in the measured mobile row. -->
                <rect x="0" y="0" width="130" height="78" fill="none" pointer-events="none" />
                <text :x="65 + G.cardsLeft / 5" y="14" text-anchor="middle" font-weight="600" fill="black">
                    Draw pile
                </text>
                <template v-if="G.cardsLeft > 0">
                    <rect
                        v-for="index in G.cardsLeft"
                        :key="'deckcard' + index"
                        :x="35 + index / 5"
                        :y="38 - index / 10"
                        width="60"
                        height="40"
                        fill="gray"
                        stroke="black"
                        stroke-width="2"
                        rx="4"
                    />
                    <rect
                        :x="35 + G.cardsLeft / 5"
                        :y="38 - G.cardsLeft / 10"
                        width="60"
                        height="40"
                        :fill="G.nextCardWeak ? 'gray' : 'lightgray'"
                        stroke="black"
                        stroke-width="2"
                        rx="4"
                    >
                        <title>
                            {{ G.cardsLeft }} cards left{{ G.nextCardWeak ? ', next is an initial plant' : '' }}
                        </title>
                    </rect>
                    <text
                        data-deck-count
                        :x="65 + G.cardsLeft / 5"
                        :y="58 - G.cardsLeft / 10"
                        text-anchor="middle"
                        dominant-baseline="central"
                        font-size="20"
                        font-weight="700"
                        fill="black"
                        pointer-events="none"
                    >
                        {{ G.cardsLeft }}
                    </text>
                    <!-- A tap target for touch screens, which never show the card's tooltip:
                         whether the next card is an initial plant (Recharged's darker card back),
                         and the plants known to sit at the bottom of the deck. -->
                    <g
                        v-if="hasDeckInfo"
                        class="deck-info-button"
                        data-deck-info
                        role="button"
                        tabindex="0"
                        aria-label="Draw pile information"
                        :aria-expanded="deckInfoOpen ? 'true' : 'false'"
                        :transform="`translate(${95 + G.cardsLeft / 5}, ${38 - G.cardsLeft / 10})`"
                        @click="deckInfoOpen = !deckInfoOpen"
                        @keydown.enter.prevent="deckInfoOpen = !deckInfoOpen"
                        @keydown.space.prevent="deckInfoOpen = !deckInfoOpen"
                    >
                        <circle r="16" fill="transparent" />
                        <circle r="8" fill="white" stroke="black" stroke-width="1.5" />
                        <text
                            text-anchor="middle"
                            dominant-baseline="central"
                            font-size="12"
                            font-weight="700"
                            font-family="serif"
                            fill="black"
                            translate="no"
                        >
                            i
                        </text>
                    </g>
                </template>
            </g>

            <g
                ref="slotPowerPlantMarket"
                data-board-slot="powerPlantMarket"
                data-tutorial="plants"
                :transform="slotT('powerPlantMarket')"
            >
                <PowerPlantMarket
                    ref="powerPlantMarket"
                    :transform="`translate(${G.map.powerPlantMarketPosition[0]}, ${G.map.powerPlantMarketPosition[1]})`"
                    :canBid="canBid()"
                    :canChoose="canChoose()"
                    :chooseablePowerPlants="getChooseablePowerPlants()"
                    :cardsLeft="G.cardsLeft"
                    :minBid="changingBid ? revisionBids[0] : G.currentBid + 1 || G.minimunBid"
                    :initialBid="changingBid ? replacementBid : undefined"
                    :editingBid="changingBid"
                    :draftKey="draftKey"
                    :maxBid="G.players[player] ? G.players[player].money : 0"
                    :nextCardWeak="G.nextCardWeak"
                    :plantDiscountActive="G.plantDiscountActive"
                    :reserveLayout="!stacked"
                    :futureMarketRows="G.map.name === 'Europe' ? 2 : 1"
                    @choosePowerPlant="choosePowerPlant($event)"
                    @bid="bid($event)"
                />
            </g>

            <!-- Map zoom: the wrapper clips the zoomed map to its own laid-out box so it
                 never spills over the market or the player boards. The zoom layer sits
                 OUTSIDE slotMap, so the layout's getBBox() measurement never sees it. -->
            <clipPath :id="mapClipId" clipPathUnits="userSpaceOnUse">
                <rect
                    v-if="mapZoomRect"
                    :x="mapZoomRect.x"
                    :y="mapZoomRect.y"
                    :width="mapZoomRect.width"
                    :height="mapZoomRect.height"
                />
            </clipPath>
            <g
                data-map-zoom
                :clip-path="mapZoomed && mapZoomRect ? `url(#${mapClipId})` : undefined"
                @click.capture="onMapClickCapture"
            >
                <rect
                    v-if="mapZoomed && mapZoomRect"
                    class="map-zoom-hit"
                    :x="mapZoomRect.x"
                    :y="mapZoomRect.y"
                    :width="mapZoomRect.width"
                    :height="mapZoomRect.height"
                    fill="transparent"
                />
                <g ref="mapZoomLayer" :transform="mapZoomT">
                    <g
                        ref="slotMap"
                        :id="mapSlotId"
                        data-board-slot="map"
                        data-tutorial="map"
                        :transform="slotT('map')"
                    >
                        <Map
                            ref="map"
                            :transform="mapTransform"
                            :playerColors="playerColors"
                            :cities="G.map.cities"
                            :tutorialCity="tutorialCity"
                            :connections="G.map.connections"
                            :gates="G.map.step3Connections"
                            :polygons="G.map.polygons"
                            :buildableCities="getBuildableCities()"
                            :buildPrices="getBuildableCityPrices()"
                            :blockedCities="G.blockedCities"
                            :strikes="G.strikes"
                            :strikeNotice="G.strikeNotice"
                            :pickableRegions="getPickableRegions()"
                            :noUraniumRegions="G.map.noUraniumRegions"
                            :houseLegend="houseLegend"
                            :devBackdrop="G.map.devBackdrop"
                            :mapRotation="mapRotation"
                            @build="build($event)"
                            @pickRegion="pickRegion($event)"
                        />
                    </g>
                </g>
            </g>

            <!-- While zoomed: a faint outline round the map's box, so it reads as a zoomed
                 view, and a minimap of the whole board with the visible part boxed. -->
            <rect
                v-if="mapZoomed && mapZoomRect && mapZoomPx > 0"
                class="map-zoom-outline"
                :x="mapZoomRect.x"
                :y="mapZoomRect.y"
                :width="mapZoomRect.width"
                :height="mapZoomRect.height"
                :stroke-width="3 / mapZoomPx"
                pointer-events="none"
            />
            <g v-if="mapZoomed && minimap" data-map-minimap @click.stop="onMinimapClick">
                <title>Overview: tap to look there</title>
                <!-- Rounded corners; the miniature and its view box are clipped to them. -->
                <clipPath :id="`${mapSlotId}-mini`" clipPathUnits="userSpaceOnUse">
                    <rect
                        :x="minimap.x"
                        :y="minimap.y"
                        :width="minimap.width"
                        :height="minimap.height"
                        :rx="8 / mapZoomPx"
                    />
                </clipPath>
                <rect
                    class="map-minimap-frame"
                    :x="minimap.x"
                    :y="minimap.y"
                    :width="minimap.width"
                    :height="minimap.height"
                    :rx="8 / mapZoomPx"
                />
                <g :clip-path="`url(#${mapSlotId}-mini)`" pointer-events="none">
                    <use :href="`#${mapSlotId}`" :transform="minimap.transform" />
                    <rect
                        class="map-minimap-view"
                        :x="minimap.view.x"
                        :y="minimap.view.y"
                        :width="minimap.view.width"
                        :height="minimap.view.height"
                        :rx="3 / mapZoomPx"
                        :stroke-width="2 / mapZoomPx"
                    />
                </g>
                <rect
                    class="map-minimap-edge"
                    :x="minimap.x"
                    :y="minimap.y"
                    :width="minimap.width"
                    :height="minimap.height"
                    :rx="8 / mapZoomPx"
                    :stroke-width="1.5 / mapZoomPx"
                    pointer-events="none"
                />
            </g>

            <!-- A plain wheel over the map scrolls the page; this says how to zoom instead.
                 A small tag in the top-left, under the house-count track, so it never
                 sits over the cities someone is looking at (Amy, 2026-12-12). -->
            <g
                v-if="mapZoomRect && mapZoomPx > 0 && wheelHintAt"
                :class="['map-wheel-hint', { shown: mapWheelHint }]"
                :transform="`translate(${wheelHintAt.x}, ${wheelHintAt.y}) scale(${1 / mapZoomPx})`"
                pointer-events="none"
                aria-hidden="true"
            >
                <rect x="0" y="0" :width="wheelHintWidth" height="24" rx="12" />
                <text ref="wheelHintText" :x="wheelHintWidth / 2" y="13">{{ zoomModifier }} + scroll to zoom</text>
            </g>

            <!-- Map zoom controls, sized in screen pixels. A row under the power plant
                 market, off the map, so no choice of map or regions puts them over a city
                 (China's corner city, 2026-12-12). -->
            <g
                v-if="mapZoomControlsAt && mapZoomPx > 0"
                data-map-zoom-controls
                :transform="`translate(${mapZoomControlsAt.x}, ${mapZoomControlsAt.y}) scale(${1 / mapZoomPx})`"
            >
                <g
                    v-for="(control, i) in mapZoomControls"
                    :key="control.name"
                    :class="['map-zoom-button', { disabled: !control.enabled }]"
                    :transform="`translate(${i * (MAP_ZOOM_BUTTON_PX + 4)}, 0)`"
                    role="button"
                    :aria-label="control.label"
                    @click.stop="control.enabled && control.action()"
                >
                    <title>{{ control.label }}</title>
                    <rect :width="MAP_ZOOM_BUTTON_PX" :height="MAP_ZOOM_BUTTON_PX" rx="5" />
                    <text :x="MAP_ZOOM_BUTTON_PX / 2" :y="MAP_ZOOM_BUTTON_PX / 2 + 1">{{ control.symbol }}</text>
                </g>
            </g>

            <!-- Japan: Free Jump indicator -->
            <g
                v-if="G.map.name === 'Japan'"
                ref="slotFreeJump"
                data-board-slot="freeJump"
                :transform="slotT('freeJump')"
            >
                <text x="330" y="93" font-size="20" font-weight="bold" fill="black">Free Jump:</text>
                <template v-for="(fjPlayer, i) in G.players">
                    <g
                        :key="'fj_' + i"
                        :transform="`translate(${480 + i * 30}, 80) scale(0.045)`"
                        :opacity="playerHasUsedFreeJump(i) ? 0.2 : 1"
                    >
                        <path
                            d="M187.698 263.636V456.017L3 341.204V169.522L80.8579 108.141L187.698 263.636Z"
                            :fill="playerColors[i]"
                            stroke="#010101"
                            stroke-width="12"
                            stroke-miterlimit="10"
                        />
                        <path
                            d="M395.724 136.361V300.164L187.698 456.017V263.636L395.724 136.361Z"
                            :fill="playerColors[i]"
                            stroke="#010101"
                            stroke-width="12"
                            stroke-miterlimit="10"
                        />
                        <path
                            d="M395.724 136.361L187.698 263.636L80.8579 108.141L304.771 4L395.724 136.361Z"
                            :fill="playerColors[i]"
                            stroke="#010101"
                            stroke-width="12"
                            stroke-miterlimit="10"
                        />
                    </g>
                </template>
            </g>

            <g
                ref="slotResources"
                data-board-slot="resources"
                data-tutorial="resources"
                :transform="slotT('resources')"
            >
                <!-- Mobile cards keep buying separate from the expandable price
                     breakdown and show all three refill rates. -->
                <ResourceBoxes
                    v-if="stacked"
                    :transform="`translate(${G.map.supplyPosition[0]}, ${G.map.supplyPosition[1]})`"
                    :gameState="G"
                    :player="player"
                    :isUsaRecharged="G.options.variant == 'recharged' && G.map.name == 'USA'"
                    :buyableResources="buyableResources()"
                    :currentStep="G.step"
                    @resize="scheduleRelayout()"
                    :bufferedBuys="bufferedBuys"
                    @buyResource="buyResource($event)"
                    @unbuyResource="unbuyResource($event)"
                />
                <Resources
                    v-else
                    ref="resources"
                    :parallelMarkets="!stacked"
                    :transform="`translate(${G.map.supplyPosition[0]}, ${G.map.supplyPosition[1]})`"
                    :isUsaRecharged="G.options.variant == 'recharged' && G.map.name == 'USA'"
                    :isMiddleEast="G.map.name == 'Middle East'"
                    :isIndiaResourceMarket="G.map.name == 'India' && G.coalPrices && G.garbagePrices && G.uraniumPrices"
                    :availableSurplusOil="
                        G.map.name == 'Middle East'
                            ? Math.max(G.oilMarket - G.oilPrices.filter((p) => p > 1).length, 0)
                            : 0
                    "
                    :buyableResources="buyableResources()"
                    :coalStorage="G.coalStorage"
                    :uraniumMineRemoval="uraniumMineRemoval"
                    :resourceResupply="getResourceResupply()"
                    :resourceResupplyNorth="getResourceResupplyNorth()"
                    :resupplyStep="displayedResupplyStep"
                    :currentStep="G.step"
                    @previewResupplyStep="resupplyPreviewStep = $event"
                    :bufferedBuys="bufferedBuys"
                    @buyResource="buyResource($event)"
                    @unbuyResource="unbuyResource($event)"
                />
            </g>

            <!-- Australia: the same uranium-mine selling table laid on its side for
                 portrait. A 104x396 strip is the worst possible shape for a full-width
                 row — it can only grow until its HEIGHT fills the row, so it ends up a
                 sliver with the whole width beside it empty. Turned through 90° the six
                 prices run left to right in the same order they run top to bottom, and
                 the row is filled by something worth reading. -->
            <g
                v-if="stacked && G.map.name === 'Australia' && G.uraniumMineMarket"
                ref="slotUraniumMines"
                data-board-slot="uraniumMines"
                :transform="slotT('uraniumMines') || 'translate(15, 112)'"
            >
                <rect x="0" y="0" width="620" height="104" rx="6" fill="#8aa84a" stroke="#4d6322" stroke-width="3" />
                <text x="310" y="26" text-anchor="middle" font-weight="700" fill="black" style="font-size: 22px">
                    Uranium mine market
                </text>
                <ResupplyBadge
                    v-if="uraniumMineRemoval != null"
                    transform="translate(514, 8) scale(1.2)"
                    resource="uranium"
                    :amount="uraniumMineRemoval"
                    :removal="true"
                />
                <g v-for="col in 6" :key="'uraniumCol' + col" :transform="`translate(${10 + (col - 1) * 100}, 0)`">
                    <text x="50" y="56" text-anchor="middle" font-weight="700" fill="black" style="font-size: 20px">
                        ${{ 8 - col }}
                    </text>
                    <rect
                        x="21"
                        y="66"
                        width="26"
                        height="26"
                        rx="3"
                        fill="goldenrod"
                        stroke="#4d6322"
                        stroke-width="1.5"
                    />
                    <rect
                        x="53"
                        y="66"
                        width="26"
                        height="26"
                        rx="3"
                        fill="goldenrod"
                        stroke="#4d6322"
                        stroke-width="1.5"
                    />
                    <Uranium
                        v-if="(G.uraniumMineMarket[6 - col] || 0) >= 1"
                        :pieceId="'uraniumMine_' + col + '_0'"
                        :targetState="{ x: 24, y: 71 }"
                    />
                    <Uranium
                        v-if="(G.uraniumMineMarket[6 - col] || 0) >= 2"
                        :pieceId="'uraniumMine_' + col + '_1'"
                        :targetState="{ x: 56, y: 71 }"
                    />
                </g>
            </g>

            <!-- Australia: uranium-mine selling table. Six price rows $7 (top) →
                 $2 (bottom), two token slots each. Sellers place one token per mine
                 on the highest empty slot; the resource refill removes from the
                 cheap (bottom) end. Below the income track and its legend (y=87),
                 with space for text ascenders and a visible gap. -->
            <g
                v-if="!stacked && G.map.name === 'Australia' && G.uraniumMineMarket"
                ref="slotUraniumMines"
                data-board-slot="uraniumMines"
                :transform="slotT('uraniumMines') || 'translate(15, 112)'"
            >
                <rect x="0" y="0" width="104" height="396" rx="6" fill="#8aa84a" stroke="#4d6322" stroke-width="3" />
                <text x="52" y="22" text-anchor="middle" font-weight="700" fill="black" style="font-size: 15px">
                    Uranium
                </text>
                <text x="52" y="38" text-anchor="middle" font-weight="600" fill="black" style="font-size: 11px">
                    mine market
                </text>
                <g v-for="row in 6" :key="'uraniumRow' + row" :transform="`translate(0, ${50 + (row - 1) * 59})`">
                    <text x="16" y="32" text-anchor="middle" font-weight="700" fill="black" style="font-size: 15px">
                        ${{ 8 - row }}
                    </text>
                    <rect
                        x="36"
                        y="14"
                        width="26"
                        height="26"
                        rx="3"
                        fill="goldenrod"
                        stroke="#4d6322"
                        stroke-width="1.5"
                    />
                    <rect
                        x="68"
                        y="14"
                        width="26"
                        height="26"
                        rx="3"
                        fill="goldenrod"
                        stroke="#4d6322"
                        stroke-width="1.5"
                    />
                    <Uranium
                        v-if="(G.uraniumMineMarket[6 - row] || 0) >= 1"
                        :pieceId="'uraniumMine_' + row + '_0'"
                        :targetState="{ x: 39, y: 19 }"
                    />
                    <Uranium
                        v-if="(G.uraniumMineMarket[6 - row] || 0) >= 2"
                        :pieceId="'uraniumMine_' + row + '_1'"
                        :targetState="{ x: 71, y: 19 }"
                    />
                </g>
            </g>

            <g
                ref="slotRoundInfo"
                data-board-slot="roundInfo"
                :transform="
                    slotT('roundInfo') || `translate(${G.map.roundInfoPosition[0]}, ${G.map.roundInfoPosition[1]})`
                "
            >
                <!-- Reserve the longest round/phase readout before a turn can
                     change it. Invisible text still uses the active language. -->
                <g v-if="!stacked" visibility="hidden" aria-hidden="true" pointer-events="none">
                    <text x="10" y="20" font-weight="600" style="font-size: 32px">Round: 99</text>
                    <text x="10" y="60" font-weight="600" style="font-size: 32px">Step: 3</text>
                    <text
                        v-for="phase in phasesForLayout"
                        :key="phase"
                        x="10"
                        y="100"
                        font-weight="600"
                        style="font-size: 32px"
                    >
                        Phase: {{ phase }}
                    </text>
                    <rect x="20" y="50" width="280" height="40" fill="none" />
                </g>
                <template v-if="gameEnded(G)">
                    <Button
                        :transform="`translate(20, 50)`"
                        :width="130"
                        :text="'Final Score'"
                        @click="endScoreVisible = true"
                    />
                    <template v-if="G.options.trackTotalSpent">
                        <Button
                            :transform="`translate(180, 50)`"
                            :width="120"
                            :text="'Game Stats'"
                            @click="spendingVisible = true"
                        />
                    </template>
                </template>
                <template v-else>
                    <text x="10" y="20" font-weight="600" fill="black" style="font-size: 32px">
                        Round: {{ G.round }}
                    </text>
                    <text x="10" y="60" font-weight="600" fill="black" style="font-size: 32px">Step: {{ G.step }}</text>
                    <text x="10" y="100" font-weight="600" fill="black" style="font-size: 32px">
                        Phase: {{ G.phase }}
                    </text>
                </template>
            </g>

            <g
                ref="slotButtons"
                data-board-slot="buttons"
                data-tutorial="turn"
                :transform="slotT('buttons') || `translate(${G.map.buttonsPosition[0]}, ${G.map.buttonsPosition[1]})`"
            >
                <PassButton
                    transform="translate(15, 15)"
                    :enabled="canUsePhaseButton"
                    :highlightButton="highlightPhaseButton"
                    :text="phaseButtonText"
                    :showText="!!preferences.textActions"
                    :width="168"
                    :height="32"
                    :icon="phaseButtonIcon"
                    :action="phaseButtonAction"
                    @click="usePhaseButton"
                />
                <!-- Host undo takes this button's place when local undo is empty;
                     a timed multiplayer offer shows its remaining seconds here. -->
                <UndoButton
                    v-if="canUndoMove()"
                    key="undo-move"
                    transform="translate(15, 56)"
                    control="undo-move"
                    text="Undo my move"
                    :showText="!!preferences.textActions"
                    :width="168"
                    :height="32"
                    :enabled="true"
                    :highlightButton="true"
                    :countdown="undoCountdown"
                    @click="undoMove()"
                />
                <UndoButton
                    v-else
                    key="undo"
                    transform="translate(15, 56)"
                    :enabled="changingBid || canUndo()"
                    :highlightButton="changingBid || canUndo()"
                    :icon="changingBid ? 'cancel' : 'undo'"
                    :text="changingBid ? 'Cancel bid edit' : 'Undo last move'"
                    :showText="!!preferences.textActions"
                    :width="168"
                    :height="32"
                    @click="useUndoButton()"
                />
                <BoardOption
                    transform="translate(15, 97)"
                    :width="30"
                    :height="32"
                    control="text-actions"
                    icon="text"
                    label="Show action labels"
                    :active="!!preferences.textActions"
                    @click="toggleTextActions()"
                />
                <BoardOption
                    transform="translate(49.5, 97)"
                    :width="30"
                    :height="32"
                    control="color-blind"
                    icon="shapes"
                    label="Color-blind mode"
                    :active="!!preferences.colorBlind"
                    @click="toggleColorBlind()"
                />
                <BoardOption
                    v-if="roundPlan || canPlanRound"
                    transform="translate(84, 97)"
                    :width="30"
                    :height="32"
                    control="plan"
                    :icon="roundPlan ? 'return' : 'plan'"
                    :label="
                        roundPlan
                            ? 'Return to live game'
                            : canPreparePremoves
                            ? 'Plan fuel, cities and powering for this round'
                            : 'Simulate the rest of this round with the game controls'
                    "
                    :active="!!roundPlan"
                    :badge="queuedMoveCount"
                    @click="
                        roundPlan
                            ? stopPlanning()
                            : myPhaseQueue && myPhaseQueue.phases.length
                            ? viewQueuedPlan()
                            : startPlanning()
                    "
                />
                <BoardOption
                    v-if="hasUnselectedRegions"
                    transform="translate(118.5, 97)"
                    :width="30"
                    :height="32"
                    control="unselected-regions"
                    icon="regions"
                    label="Show unselected regions"
                    :active="preferences.showUnselectedRegions !== false"
                    @click="toggleUnselectedRegions()"
                />
                <BoardOption
                    transform="translate(153, 97)"
                    :width="30"
                    :height="32"
                    control="rules"
                    icon="rules"
                    label="Rules"
                    :toggle="false"
                    @click="rulesVisible = true"
                />
                <!-- Christmas season only (Dec 1 - Jan 6): on a row of its own so it is
                     noticed, and gone by itself afterwards. Cycles On -> Calm -> Off. -->
                <!-- Your own house skin: your house, wearing it. Tap to pick another (the strip is drawn last in
                     the scene, so it sits over everything). First on the row, so it never moves. -->
                <g
                    v-if="canPickHouseLook"
                    :class="['button', 'enabled', 'house-look-button', { open: housePickerOpen }]"
                    data-board-control="house-look"
                    role="button"
                    :aria-label="myHouseLookLabel"
                    :aria-expanded="housePickerOpen ? 'true' : 'false'"
                    tabindex="0"
                    transform="translate(15, 133)"
                    @click.stop="housePickerOpen = !housePickerOpen"
                    @keydown.enter.prevent="housePickerOpen = !housePickerOpen"
                    @keydown.space.prevent="housePickerOpen = !housePickerOpen"
                >
                    <rect
                        class="house-look-background board-control-border"
                        width="65"
                        height="32"
                        rx="4"
                        stroke="black"
                    />
                    <House
                        pieceId="house-look"
                        :targetState="{ x: 12, y: 3 }"
                        :owner="player"
                        :color="playerColors[player]"
                        :scale="0.057"
                        :label="myHouseLookLabel"
                    />
                    <path
                        :d="housePickerOpen ? 'M44 19l6-6 6 6' : 'M44 13l6 6 6-6'"
                        fill="none"
                        stroke="black"
                        stroke-width="1.7"
                        pointer-events="none"
                    />
                </g>
                <!-- Others' house skins: only when someone else at the table wears one. Left of the snowflake,
                     so it stays put when the snowflake leaves in January. Cycles On -> Calm -> Off. -->
                <BoardOption
                    v-if="othersWearSkins"
                    :transform="`translate(${othersSkinsX}, 133)`"
                    :width="30"
                    :height="32"
                    control="skins"
                    :icon="'skins-' + othersSkinsSetting"
                    :label="othersSkinsLabel"
                    :active="othersSkinsSetting !== 'off'"
                    @click="cycleOthersHouseEffects()"
                />
                <BoardOption
                    v-if="holidaySeason"
                    :transform="`translate(${holidayX}, 133)`"
                    :width="30"
                    :height="32"
                    control="holiday"
                    :icon="'holiday-' + holidaySetting"
                    :label="holidayLabel"
                    :active="holidaySetting !== 'off'"
                    @click="cycleHolidayDecorations()"
                />
            </g>

            <g
                ref="slotPlayerBoards"
                data-board-slot="playerBoards"
                data-tutorial="players"
                :transform="slotT('playerBoards')"
            >
                <template v-for="(playerIndex, i) in adjustedPlayerOrder">
                    <PlayerBoard
                        :key="'B' + playerIndex"
                        :transform="`translate(${G.map.playerBoardsPosition[0]}, ${
                            G.map.playerBoardsPosition[1] + playerBoardOffset(i)
                        })`"
                        :player="G.players[playerIndex]"
                        :color="playerColors[playerIndex]"
                        :avatar="avatars[playerIndex]"
                        :owner="playerIndex"
                        :isCurrentPlayer="isCurrentPlayer(playerIndex) && !poweringSubmitting"
                        :ended="gameEnded(G)"
                        :isPlayer="player == playerIndex"
                        :ranking="finalRanking(G.players[playerIndex]).ranking"
                        :tied="finalRanking(G.players[playerIndex]).tied"
                        :showMoney="player == playerIndex || moneyIsPublic || G.analysisMoney === 'hypothetical'"
                        :moneyEditable="canEditAnalysisMoney()"
                        @editMoney="openAnalysisMoney(playerIndex)"
                        :hypotheticalMoney="
                            G.analysisMoney === 'hypothetical' && !(G.analysisKnownMoney || []).includes(playerIndex)
                        "
                        :showBid="!G.options.fastBid"
                        :phase="G.phase"
                        :isAustralia="G.map.name === 'Australia'"
                        :showAutoPass="player == playerIndex && showAutoPass"
                        :reserveAutoPass="player == playerIndex && reserveAutoPass"
                        :autoPass="!!G.options.showMoney || !!(settings && settings[autoPassSetting])"
                        :autoPassPublic="!!G.options.showMoney"
                        :autoPassSetting="autoPassSetting"
                        :autoPassDisabled="!canEditAuctionSettings"
                        @toggleAutoPass="toggleAutoPass()"
                        @powerPlantClick="powerPlantClick($event)"
                        @discardResource="discardResource($event)"
                    />
                </template>
            </g>

            <!-- Your house skin picker: your house in every look (two rows of four, within the buttons' width), just
                 under its button. Last in the scene so nothing paints over it; a tap anywhere else closes it. -->
            <g
                v-if="housePickerOpen && canPickHouseLook"
                class="house-look-picker"
                :transform="slotT('buttons') || `translate(${G.map.buttonsPosition[0]}, ${G.map.buttonsPosition[1]})`"
                @keydown.esc="housePickerOpen = false"
            >
                <rect
                    x="-20000"
                    y="-20000"
                    width="40000"
                    height="40000"
                    fill="transparent"
                    @click.stop="housePickerOpen = false"
                />
                <g transform="translate(15, 169)" role="listbox" aria-label="Your house skin">
                    <rect
                        class="house-look-panel"
                        width="168"
                        :height="12 + Math.ceil(houseLookChoices.length / 4) * 42 - 4"
                        rx="6"
                    />
                    <g
                        v-for="(choice, i) in houseLookChoices"
                        :key="choice.effect"
                        :class="['house-look-choice', { current: choice.current, locked: !choice.allowed }]"
                        :data-house-look="choice.effect"
                        :transform="`translate(${6 + (i % 4) * 40}, ${6 + Math.floor(i / 4) * 42})`"
                        role="option"
                        :aria-selected="choice.current ? 'true' : 'false'"
                        :aria-disabled="choice.allowed ? undefined : 'true'"
                        :aria-label="houseLookChoiceLabel(choice)"
                        tabindex="0"
                        @click.stop="pickHouseLook(choice)"
                        @keydown.enter.prevent="pickHouseLook(choice)"
                        @keydown.space.prevent="pickHouseLook(choice)"
                    >
                        <rect class="house-look-cell" width="36" height="38" rx="5" />
                        <House
                            :pieceId="'house-look-' + choice.effect"
                            :targetState="{ x: 6, y: 6 }"
                            :owner="player"
                            :color="playerColors[player]"
                            :scale="0.052"
                            :effect="choice.effect"
                            :label="houseLookChoiceLabel(choice)"
                        />
                        <text v-if="choice.supporterOnly" class="house-look-heart" x="33" y="11">♥</text>
                    </g>
                </g>
            </g>
        </svg>

        <div class="chat-tabs-host"></div>
        <div class="journal-and-chat">
            <InlineLog v-if="G" :entries="logReversed.slice().reverse()" :state="G" />
            <div class="chat-host"></div>
        </div>

        <div v-if="analysisMoneyTarget !== null" class="modal visible" @keydown.esc.prevent="closeAnalysisMoney">
            <form
                ref="analysisMoneyForm"
                class="modal-content analysis-money-form"
                role="dialog"
                aria-modal="true"
                aria-labelledby="analysis-money-title"
                @submit.prevent="saveAnalysisMoney"
                @keydown.tab="trapAnalysisMoneyFocus"
            >
                <h2 id="analysis-money-title">Edit analysis money</h2>
                <p translate="no">{{ G && G.players[analysisMoneyTarget].name }}</p>
                <label for="analysis-money-input">Money</label>
                <input
                    id="analysis-money-input"
                    ref="analysisMoneyInput"
                    v-model="analysisMoneyValue"
                    type="number"
                    min="0"
                    max="9999"
                    step="1"
                    required
                    :disabled="analysisMoneyPending"
                    aria-describedby="analysis-money-help"
                />
                <p id="analysis-money-help">Enter a whole number from 0 to 9999, not below the outstanding bid.</p>
                <p v-if="analysisMoneyError" role="alert">{{ analysisMoneyError }}</p>
                <p v-if="analysisMoneyPending" role="status">Waiting for analysis update…</p>
                <button type="submit" :disabled="!canEditAnalysisMoney() || !validAnalysisMoney">Save</button>
                <p v-if="analysisMoneyPending">Closing refreshes the board but does not cancel the submitted edit.</p>
                <button v-if="analysisMoneyPending" type="button" @click="closeAnalysisMoney">Close and refresh</button>
                <button v-else type="button" @click="closeAnalysisMoney">Cancel</button>
            </form>
        </div>

        <div v-if="G" :class="['modal', { visible: confirmVisible }]">
            <div class="modal-content">
                <span class="close" @click="confirmVisible = false">&times;</span>
                <div class="modal-title">Confirm</div>
                <div class="confirm-message">{{ confirmMessage }}</div>
                <div class="confirm-buttons">
                    <button class="confirm-button" @click="confirmPass()">OK</button>
                    <button class="confirm-button" @click="confirmVisible = false">Cancel</button>
                </div>
            </div>
        </div>

        <div v-if="G && freeJumpCity" :class="['modal', { visible: freeJumpVisible }]">
            <div class="modal-content">
                <span
                    class="close"
                    @click="
                        freeJumpVisible = false;
                        freeJumpCity = null;
                    "
                    >&times;</span
                >
                <div class="modal-title">Free Jump — {{ freeJumpCity.name }}</div>
                <div class="confirm-message" v-if="freeJumpNormalPrice !== null">
                    Use your Free Jump to build here for ${{ freeJumpSlotPrice }} (slot cost only), or pay the full
                    connection price of ${{ freeJumpNormalPrice }} and save the jump for later.
                </div>
                <div class="confirm-message" v-else>
                    Use your Free Jump to build here for ${{ freeJumpSlotPrice }} (slot cost only)? This city is not
                    reachable from your network otherwise.
                </div>
                <div class="confirm-buttons">
                    <button class="confirm-button" @click="confirmFreeJump(true)">
                        Use Free Jump (${{ freeJumpSlotPrice }})
                    </button>
                    <button v-if="freeJumpNormalPrice !== null" class="confirm-button" @click="confirmFreeJump(false)">
                        Pay Full Price (${{ freeJumpNormalPrice }})
                    </button>
                    <button
                        class="confirm-button"
                        @click="
                            freeJumpVisible = false;
                            freeJumpCity = null;
                        "
                    >
                        Cancel
                    </button>
                </div>
            </div>
        </div>

        <!-- The draw pile's (i): cards left, the next card's back, and the plants known to sit
             at the bottom of the deck, shown as the market shows them. -->
        <div v-if="G && deckInfoOpen && hasDeckInfo" class="modal visible" @click.self="deckInfoOpen = false">
            <div class="modal-content deck-info-modal" role="dialog" aria-label="Draw pile">
                <span class="close" @click="deckInfoOpen = false">&times;</span>
                <div class="modal-title">Draw pile</div>
                <div class="deck-info-line">{{ G.cardsLeft }} cards left</div>
                <template v-if="G.options.variant == 'recharged'">
                    <div v-if="G.nextCardWeak" class="deck-info-line">The next card is an initial plant</div>
                    <div v-else class="deck-info-line">The next card is not an initial plant</div>
                </template>
                <template v-if="deckBottom.length">
                    <div class="deck-info-heading">Bottom of the deck</div>
                    <svg
                        class="deck-bottom-cards"
                        data-deck-bottom
                        :viewBox="`0 0 ${4 * 68} ${Math.ceil(deckBottom.length / 4) * 48}`"
                    >
                        <Card
                            v-for="(plant, i) in deckBottom"
                            :key="'bottom' + plant.number"
                            :targetState="{ x: (i % 4) * 68 + 4, y: Math.floor(i / 4) * 48 + 4 }"
                            :powerPlant="plant"
                        />
                    </svg>
                    <div v-if="deckShuffled" class="deck-info-note">
                        The deck was shuffled for Step 3, so these are still in it, shown in plant order.
                    </div>
                    <div v-else class="deck-info-note">Top of this group first; the last card is the very bottom.</div>
                </template>
            </div>
        </div>

        <!-- Sole-buyer confirmation: choosing a plant when you're the only remaining
             buyer purchases it outright, so confirm before committing. -->
        <div v-if="G && soleBuyerPlant" class="modal visible">
            <div class="modal-content">
                <span class="close" @click="soleBuyerPlant = null">&times;</span>
                <div class="modal-title">Buy Power Plant {{ plantLabel(soleBuyerPlant.number) }}</div>
                <div class="confirm-message">
                    You are the only player who can still buy. Buy Power Plant
                    {{ plantLabel(soleBuyerPlant.number) }} for ${{ soleBuyerPrice() }}?
                </div>
                <div class="confirm-buttons">
                    <button class="confirm-button" @click="confirmSoleBuyerPurchase()">
                        Buy for ${{ soleBuyerPrice() }}
                    </button>
                    <button class="confirm-button" @click="soleBuyerPlant = null">Cancel</button>
                </div>
            </div>
        </div>

        <!-- chooseColors: shown on the current player's turn during the color draft.
             No close button — picking a color is required to proceed. -->
        <div v-if="G && canChooseColor()" class="modal visible">
            <div class="modal-content">
                <div class="modal-title">Choose your color</div>
                <div class="confirm-message">Pick the color you'll play as.</div>
                <!-- Custom colours already in the game, so the picker can steer clear of them. -->
                <div v-if="customColorPlayers.length" class="custom-colors-notice" data-custom-colors>
                    <div>These players already have custom colors:</div>
                    <div class="custom-colors-chips">
                        <span
                            v-for="entry in customColorPlayers"
                            :key="'CC' + entry.id"
                            class="custom-color-chip"
                            :data-bgs-player="entry.id"
                            :style="{ backgroundColor: entry.color, color: colorText(entry.color) }"
                            >{{ entry.name }}</span
                        >
                    </div>
                    <div>Please pick a different color, to avoid confusion.</div>
                    <div v-if="getChooseableColors().some(colorTooClose)" class="custom-colors-mark">
                        ⚠ marks a color too close to a custom color.
                    </div>
                </div>
                <div class="confirm-buttons">
                    <button
                        v-for="color in getChooseableColors()"
                        :key="color"
                        :class="['confirm-button', { 'color-too-close': colorTooClose(color) }]"
                        :data-too-close="colorTooClose(color) ? 'true' : null"
                        :title="colorTooClose(color) ? 'Too close to a custom color' : null"
                        :style="`background-color: ${color}; color: white; text-shadow: 0 0 3px black;`"
                        @click="chooseColor(color)"
                    >
                        <span>{{ color }}</span>
                        <span v-if="colorTooClose(color)" aria-hidden="true">⚠</span>
                    </button>
                </div>
            </div>
        </div>

        <div v-if="G && discardedPowerPlant" :class="['modal', { visible: discardVisible }]">
            <div class="modal-content">
                <div class="modal-title">Discard Resources</div>
                <div class="confirm-message">Choose which resources to discard:</div>
                <div
                    v-for="(r, i) in resourcesToDiscard"
                    :key="'R' + i"
                    class="confirm-message"
                    style="text-align: center"
                >
                    {{ r.name }}: <input v-model="r.value" type="number" min="0" :max="r.max" style="width: 3em" />
                </div>
                <div class="confirm-buttons">
                    <button class="confirm-button" :disabled="discardInvalid()" @click="confirmDiscard()">OK</button>
                </div>
            </div>
        </div>

        <!-- Final standings: one row per player, so any number of players fits a phone. -->
        <div v-if="G && gameEnded(G)" :class="['modal', { visible: endScoreVisible }]">
            <div class="modal-content result-modal">
                <span class="close" @click="endScoreVisible = false">&times;</span>
                <div class="modal-title">Final Score</div>
                <div class="table-scroll">
                    <table class="result-table standings-table">
                        <thead>
                            <tr>
                                <th>Place</th>
                                <th class="result-player">Player</th>
                                <th>Cities Powered</th>
                                <th>Money</th>
                                <th>Total Cities</th>
                            </tr>
                        </thead>
                        <tbody>
                            <tr
                                v-for="player in sortedPlayers"
                                :key="'FS' + player.id"
                                :class="{ 'result-winner': finalRanking(player).ranking == 1 }"
                            >
                                <td data-final-place class="result-place">{{ placeLabel(player) }}</td>
                                <td class="result-player">
                                    <span
                                        class="result-chip"
                                        :data-bgs-player="player.id"
                                        :title="player.name"
                                        :style="{
                                            backgroundColor: playerColors[player.id],
                                            color: colorText(playerColors[player.id]),
                                        }"
                                        >{{ player.name }}</span
                                    >
                                </td>
                                <td>{{ player.citiesPowered }}</td>
                                <td>{{ player.money }}</td>
                                <td>{{ player.cities.length }}</td>
                            </tr>
                        </tbody>
                    </table>
                </div>
            </div>
        </div>

        <!-- Game stats: a row per statistic and a column per player, with the labels pinned
             while the players scroll sideways on narrow screens. -->
        <div v-if="G && gameEnded(G)" :class="['modal', { visible: spendingVisible }]">
            <div class="modal-content result-modal">
                <span class="close" @click="spendingVisible = false">&times;</span>
                <div class="modal-title">Game Stats</div>
                <div class="table-scroll">
                    <table class="result-table stats-table">
                        <thead>
                            <tr>
                                <th class="result-label"></th>
                                <th v-for="player in sortedPlayers" :key="'GS' + player.id">
                                    <span
                                        class="result-chip"
                                        :data-bgs-player="player.id"
                                        :title="player.name"
                                        :style="{
                                            backgroundColor: playerColors[player.id],
                                            color: colorText(playerColors[player.id]),
                                        }"
                                        >{{ player.name }}</span
                                    >
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            <tr v-for="row in spendingRows" :key="'GS_' + row.label">
                                <td class="result-label">{{ row.label }}</td>
                                <td v-for="player in sortedPlayers" :key="'GS' + player.id + row.label">
                                    {{ row.value(player) }}
                                </td>
                            </tr>
                        </tbody>
                    </table>
                </div>
            </div>
        </div>

        <div v-if="G" :class="['modal', { visible: rulesVisible }]">
            <div class="modal-content">
                <span class="close" @click="rulesVisible = false">&times;</span>
                <div class="modal-title">Rules Summary: {{ G.map.name }}</div>
                <div class="modal-body">
                    <div>
                        <strong>Phases:</strong>
                        <ul>
                            <li>Determine Turn Order by number of cities built and highest power plant owned</li>
                            <li>Buy Power Plants from the actual market (minimum bid is power plant number)</li>
                            <li v-if="G.options.turnOrderAuctions">
                                Bidding goes in turn order from the player who chose the plant; tied bids are won in the
                                same order
                            </li>
                            <li>Buy Resources in reverse turn order from the resource market</li>
                            <li>Build Cities in reverse turn order paying 10/15/20 plus connection cost</li>
                            <li>
                                Bureaucracy: spend resources to use power plants, collect money according to cities
                                supplied, resupply resource market
                            </li>
                        </ul>
                    </div>
                    <div>
                        <strong>Steps:</strong>
                        <ul>
                            <li>
                                <strong>Step 1:</strong>
                                <ul>
                                    <li>One player per city</li>
                                    <li>
                                        Resource Resupply: {{ G.resourceResupply[0] }}
                                        <template v-if="G.resourceResupplyNorth">
                                            (S), {{ G.resourceResupplyNorth[0] }} (N)
                                        </template>
                                    </li>
                                    <li v-if="G.map.uraniumMineResupply">
                                        Uranium market: remove
                                        {{ G.map.uraniumMineResupply[G.players.length - 2][0] }}
                                        token(s) from the cheapest slots
                                    </li>
                                    <li v-if="G.map.name === 'Manhattan'">
                                        Bureaucracy: move the two highest future-market plants to the discard pile (see
                                        Map Specific Rules for the full deck cycle)
                                    </li>
                                    <li v-else>Bureaucracy: remove highest power plant from market</li>
                                </ul>
                            </li>
                            <li v-if="G.map.name !== 'Manhattan'">
                                <strong>Step 2:</strong>
                                <ul>
                                    <li v-if="G.map.name === 'Middle East'">
                                        Starts at the next phase after the Step 3 card is drawn for the first time (it
                                        goes back under the shuffled stack); cities do not trigger it
                                    </li>
                                    <li v-if="G.map.name === 'Middle East'">
                                        When it starts, the two smallest power plants leave the market, a new one drawn
                                        after each
                                    </li>
                                    <li v-else>
                                        Starts after building phase where a player has
                                        {{ G.citiesToStep2 }} or more cities
                                    </li>
                                    <li v-if="G.map.name !== 'Middle East'">
                                        Also starts after a building phase where every city has a house (all Step 1
                                        slots filled), even if no player reached
                                        {{ G.citiesToStep2 }}
                                    </li>
                                    <li v-if="G.map.name !== 'Middle East' && G.map.name !== 'Europe'">
                                        When it starts, the smallest power plant leaves the market and a new one is
                                        drawn
                                    </li>
                                    <li>Two players per city</li>
                                    <li>
                                        Resource Resupply: {{ G.resourceResupply[1] }}
                                        <template v-if="G.resourceResupplyNorth">
                                            (S), {{ G.resourceResupplyNorth[1] }} (N)
                                        </template>
                                    </li>
                                    <li v-if="G.map.uraniumMineResupply">
                                        Uranium market: remove
                                        {{ G.map.uraniumMineResupply[G.players.length - 2][1] }}
                                        token(s) from the cheapest slots
                                    </li>
                                    <li>Bureaucracy: remove highest power plant from market</li>
                                </ul>
                            </li>
                            <li v-if="G.map.name !== 'Manhattan'">
                                <strong>Step 3:</strong>
                                <ul>
                                    <li>Starts after the "Step 3" card is drawn from the deck</li>
                                    <li v-if="G.map.name !== 'China'">
                                        When it starts, the Step 3 card and the smallest power plant leave the market,
                                        and the draw pile is shuffled
                                    </li>
                                    <li v-if="earlyStep3StartsStep2">
                                        If the Step 3 card is drawn before Step 2 has begun, Step 2 begins first, with
                                        its own setup, and Step 3 follows straight after
                                    </li>
                                    <li>Three players per city</li>
                                    <li>
                                        Resource Resupply: {{ G.resourceResupply[2] }}
                                        <template v-if="G.resourceResupplyNorth">
                                            (S), {{ G.resourceResupplyNorth[2] }} (N)
                                        </template>
                                    </li>
                                    <li v-if="G.map.uraniumMineResupply">
                                        Uranium market: remove
                                        {{ G.map.uraniumMineResupply[G.players.length - 2][2] }}
                                        token(s) from the cheapest slots
                                    </li>
                                    <li>Bureaucracy: remove lowest power plant from market</li>
                                    <li>All power plants available for auction</li>
                                </ul>
                            </li>
                        </ul>
                    </div>
                    <div>
                        Game ends after building phase where a player has {{ G.citiesToEndGame }} or more cities.<br />
                        The winner is the player that can power the most cities. Money and number of cities built are
                        tiebreakers.
                    </div>
                    <template v-if="mapSpecificRules">
                        <br />
                        <div>
                            <strong>Map Specific Rules:</strong><br />
                            <span class="map-specific-rules">{{ mapSpecificRules }}</span>
                        </div>
                    </template>
                    <br />
                    <div>
                        <strong>Deck build:</strong><br />
                        <!-- One span per sentence: the catalogues translate each template sentence. -->
                        <span class="map-specific-rules"
                            ><template v-for="(sentence, i) in deckBuild.standard"
                                ><span :key="'deck-build-' + i">{{ sentence }}</span
                                >{{ ' ' }}</template
                            ></span
                        >
                        <template v-if="deckBuild.map.length">
                            <br />
                            <span class="map-specific-rules"
                                ><strong>On {{ G.map.name }}:</strong
                                ><template v-for="(sentence, i) in deckBuild.map"
                                    >{{ ' ' }}<span :key="'map-deck-build-' + i">{{ sentence }}</span></template
                                ></span
                            >
                        </template>
                    </div>
                    <br />
                    <div>
                        <strong>Payment Table</strong>
                        <div class="table-scroll">
                            <table class="payment-table">
                                <!-- The whole table, so this agrees with the city track on the
                                     board. Counting to citiesToEndGame stopped one column short
                                     of the number that ends the game — and a player can finish
                                     holding more cities than that, having built in the same
                                     phase as whoever triggered it. -->
                                <tr>
                                    <td><strong>Powered cities</strong></td>
                                    <template v-for="(income, count) in G.paymentTable">
                                        <td :key="'cities' + count">{{ count }}</td>
                                    </template>
                                </tr>
                                <tr>
                                    <td><strong>Payment</strong></td>
                                    <template v-for="(income, count) in G.paymentTable">
                                        <td :key="'payment' + count">${{ income }}</td>
                                    </template>
                                </tr>
                            </table>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </div>
</template>
<script lang="ts">
import { isEqual } from 'lodash';
import './buttons/board-control.css';
import { resolvePlayerColors, colorText, coloursClash, customPlayerColors } from '../player-colors';
import InlineLog from './InlineLog.vue';
import { MAX_ANALYSIS_MONEY } from 'powergrid-engine/src/analysis-money';
import { Vue, Component, Prop, Watch, Provide, ProvideReactive, Ref } from 'vue-property-decorator';
import { MoveName, deckBottomPlants, deckBottomShuffled, ended, playersSortedByScore, reconstructState } from 'powergrid-engine';
import type { GameState, LogItem, Move, Player } from 'powergrid-engine';
import { deckBuildText, DeckBuildText } from 'powergrid-engine/src/deckBuildText';
import { plantLabel } from 'powergrid-engine/src/powerPlants';
import { EventEmitter } from 'events';
import {
    bufferedBuyCounts,
    engineRefusedIt,
    lastBuyIndex,
    matchesTurnBuffer,
    rebaseTurnBuffer,
    replayTurnBuffer as replayBuffer,
    takesBackOwnMoves,
} from '../util/turn-buffer';
import { UIData, Preferences } from '../types/ui-data';
import { Card, House, Coal, Oil, Garbage, Uranium } from './pieces';
import { Button, PassButton, UndoButton, BoardOption } from './buttons';
import HouseSkinDefs from './pieces/HouseSkinDefs.vue';
import { isPlatformUndoActive, nextCountdownTickMs, remainingUndoSeconds } from '../util/platform-undo';
import PlayerBoard from './PlayerBoard.vue';
import Calculator from './Calculator.vue';
import PowerPlantMarket from './boards/PowerPlantMarket.vue';
import PlayerOrder from './boards/PlayerOrder.vue';
import CityCount from './boards/CityCount.vue';
import Map from './boards/Map.vue';
import GeographicBackground from './boards/GeographicBackground.vue';
import type { MapBounds } from '../geography';
import ResourceBoxes from './boards/ResourceBoxes.vue';
import RoundPlanner from './RoundPlanner.vue';
import {
    CLICK_SLOP_PX,
    clampZoom,
    IDENTITY as MAP_ZOOM_IDENTITY,
    isZoomed,
    MAP_ZOOM_MAX,
    MAP_ZOOM_STEP,
    MapZoom,
    pan as panMapZoom,
    Rect,
    zoomAt,
    centreOn,
    minimapBox,
    visibleRect,
    zoomCentre,
    zoomTransform,
} from '../util/map-zoom';
import {
    copyState,
    nextPlanningPhase,
    startRoundPlan,
    planMove,
    replayRoundPlan,
    RoundPlan,
    FuelTarget,
    planFuel,
    plannedFuelCost,
} from 'powergrid-engine/src/planning';
import { PhasePlan, PremoveCommand, canQueuePhases } from 'powergrid-engine/src/premoves';
import { completedPhases, entriesAfterUndo, powerFreePlants } from '../util/round-plan';
import Resources from './boards/Resources.vue';
import ResupplyBadge from './boards/ResupplyBadge.vue';
import { LogMove } from 'powergrid-engine/src/log';
import {
    awaitsPermit,
    isUraniumMine,
    Phase,
    playerTimeUsed,
    PowerPlant,
    PowerPlantType,
    ResourceType,
} from 'powergrid-engine/src/gamestate';
import { City, maps, mapsRecharged } from 'powergrid-engine/src/maps';
import { formatDuration } from '../util/time';
import { detectFoldableModel, isFoldablePhone } from '../util/foldable';
import { replayStats, returnOnPlantSpend, revenueShare, ReplayStats } from '../util/game-stats';
import { HolidayDecorations, inHolidaySeason, nextHolidaySetting } from '../util/holiday';
import {
    HOUSE_EFFECT_NAMES,
    HouseLookChoice,
    houseLookChoices,
    nextOthersHouseEffects,
    OthersHouseEffects,
    othersWearSkins,
} from '../util/house-effects';
import { playerOrderForDisplay } from '../util/player-order';
import { freePlantMoves, canAutoFinishPowering, poweredCities } from '../util/powering';
import { bidRevision, canReopenPowering } from 'powergrid-engine/src/choice-revisions';
import { alpineCitiesOwned, alpineEligible, availableMoves, canStoreFuel } from 'powergrid-engine/src/available-moves';
import {
    MIDDLE_EAST_STEP3_CARD_FIRST,
    MIDDLE_EAST_STEP3_CARD_SECOND,
    powerIncome,
    updatePlayerCapacity,
} from 'powergrid-engine/src/engine';
import { inactiveMapNetwork } from '../util/inactive-map';
import { desktopBoardLayout, PLAYER_SETTING_ROW_HEIGHT } from '../util/board-layout';
import { measureBoardBox } from '../util/measure-board';
import type { BoardBox } from '../util/board-layout';

// Portrait layout: the rows the scene is broken into, top to bottom. Slots on
// the same row sit side by side and share one scale. Names map to the `slotX`
// refs on the wrapper groups in the template; a slot whose group is absent for
// this map (Australia's mine market, Japan's free jump) is simply skipped.
/** CSS pixels reserved under the map in the stacked layout for the zoom button row. */
const MAP_ZOOM_STRIP_PX = 34;
const STACK_ROWS: string[][] = [
    ['cityCount', 'playerOrder'],
    ['map'],
    // Everything that is chrome or reference-only shares ONE row, so the three
    // markets below can have a row of their own to grow into. John's call at the
    // phone, 2026-08-19: the market is what you read and tap during an auction;
    // the draw pile and the round readout are things you glance at.
    ['buttons', 'roundInfo', 'powerPlantDeck'],
    ['powerPlantMarket'],
    ['resources'],
    ['uraniumMines'],
    ['freeJump'],
    ['playerBoards'],
];
/** Width of the stacked canvas in scene units — kept at the usual scene width
 *  so the numbers stay recognisable next to the per-map coordinates. */
const STACK_WIDTH = 1465;
const STACK_PAD = 16;
const STACK_GAP = 28;
/** A small strip magnified without limit looks broken rather than legible. */
const STACK_MAX_SCALE = 4;
/**
 * No single row may fill more than this share of the screen, so the row below it
 * always peeks and the page reads as scrollable. Without it a tall, narrow board
 * (Manhattan takes 92% of an iPhone XR) looks like the whole page.
 */
const STACK_MAX_ROW_SCREENS = 0.72;
/**
 * Per-slot ceilings, for groups that share a row with something that deserves
 * the space more. The round/step/phase readout is text and only needs to be
 * readable; the buttons next to it are tap targets and want every pixel.
 */
const STACK_SLOT_MAX_SCALE: Record<string, number> = {
    roundInfo: 1.9,
    playerOrder: 2.5,
};
/**
 * Share of the canvas width a slot may occupy. The market is held short of the
 * full width on purpose: stretched edge to edge, "Actual Market" sits under the
 * far left of the screen and the bid OK button under the far right — the two
 * spots a thumb reaches worst while holding the phone.
 *
 * This has to be a WIDTH budget rather than a scale ceiling, because the market's
 * own width varies: Benelux authors `actualMarketWidth: 495`, and it shrinks again
 * in Step 3 once the future market is gone. A fixed scale that centred Bremen left
 * Benelux at 97% of the canvas, i.e. still touching both edges.
 */
const STACK_SLOT_MAX_WIDTH: Record<string, number> = {
    powerPlantMarket: 0.88,
    // The box market is one tall stack of full-width buttons; run edge to edge it
    // reads as though it had been cropped rather than laid out.
    resources: 0.94,
};

// Where a map's house-price key goes, by map name, overriding the position a game saved in
// G.map (see the houseLegend getter). Hawaii: the open sea in the bottom-left corner, under the ferry. Not the
// top-right: the zoom buttons sit at the top-right of the map's box, and that box shrinks with the regions in play.
const HOUSE_LEGEND_POSITION: Record<string, [number, number]> = {
    HawaiiCustom: [80, 880],
};

const slotRef = (name: string) => `slot${name[0].toUpperCase()}${name.slice(1)}`;
// How long a Middle East Step 3 card notice stays up, unless tapped away first.
const STEP_CARD_NOTICE_MS = 8000;
const round = (n: number, digits = 2) => Number(n.toFixed(digits));
let nextGeographyClipId = 0;

@Component({
    created(this: Game) {
        this.emitter.on('analysisMoneyResult', this.onAnalysisMoneyResult);
        this.emitter.on('replayStart', () => {
            this.cancelAnalysisMoney();
            this.paused = true;
            this.emitter.emit('replay:info', {
                start: 1,
                current: this.G!.log.filter((l) => l.type == 'move').length,
                end: this._futureState!.log.filter((l) => l.type == 'move').length,
            });
        });

        this.emitter.on('replayTo', (to: number) => {
            const log = this._futureState!.log.map((l, i) => ({ index: i, ...l })).filter((l) => l.type == 'move');
            to = log[to - 1].index;

            // Public reconstruction uses recorded draws for card identities while
            // tracking the full physical deck separately, including bottomed cards.
            this.replaceState(reconstructState(this._futureState!, to + 1), false);

            this.emitter.emit('replay:info', {
                start: 1,
                current: this.G!.log.filter((l) => l.type == 'move').length + this.G!.hiddenLog.length,
                end: this._futureState!.log.filter((l) => l.type == 'move').length,
            });
        });

        this.emitter.on('replayEnd', () => {
            this.paused = false;
            this.emitter.emit('fetchState');
        });
    },
    components: {
        GeographicBackground,
        InlineLog,
        PlayerBoard,
        Card,
        House,
        Coal,
        Oil,
        Garbage,
        Uranium,
        PassButton,
        UndoButton,
        BoardOption,
        HouseSkinDefs,
        Button,
        Calculator,
        RoundPlanner,
        PowerPlantMarket,
        PlayerOrder,
        CityCount,
        Map,
        Resources,
        ResourceBoxes,
        ResupplyBadge,
    },
})
export default class Game extends Vue {
    // Labels the shuffled decks' extra copies of a plant number, e.g. "46 (Deck 2)".
    plantLabel(number: number): string {
        return plantLabel(number);
    }

    @Prop()
    private state?: GameState;

    @Prop()
    @ProvideReactive()
    player?: number;

    @Prop()
    emitter!: EventEmitter;

    @Prop({ default: false })
    interactionDisabled!: boolean;

    @Prop()
    tutorialMove?: (move: Move) => void;

    @Prop()
    tutorialCity?: string;

    @Prop()
    avatars!: string[];

    /** BGS can take back this player's last saved move (protocol `undo:available`). */
    @Prop({ default: false })
    undoAvailable!: boolean;

    @Prop({ default: null })
    undoExpiresAt!: number | null;

    @Prop({ default: null })
    settings!: Record<string, unknown> | null;

    analysisMoneyTarget: number | null = null;
    analysisMoneyValue = '';
    analysisMoneyPending = false;
    analysisMoneyError = '';
    private analysisMoneyReturnFocus: Element | null = null;

    // Deliberately a method: host preferences can be plain, force-updated objects.
    canEditAnalysisMoney(): boolean {
        return !!(
            this.preferences.analysis &&
            this.G &&
            this.committedState &&
            this.G.newTurn !== false &&
            this.player != null &&
            this.G.players[this.player] &&
            this.G.currentPlayers.includes(this.player) &&
            !ended(this.G) &&
            !this.paused &&
            !this.interactionDisabled &&
            !this.tutorialMove &&
            !this.roundPlan &&
            !this.turnMoves.length &&
            !this.pendingPlanId &&
            !this.changingBid &&
            !this.poweringSubmitting &&
            !this.undoRequested &&
            !this.recentLocalUndo &&
            !this.analysisMoneyPending
        );
    }

    get validAnalysisMoney(): boolean {
        const target = this.analysisMoneyTarget;
        if (target === null || !this.G?.players[target] || !this.analysisMoneyValue.trim()) return false;
        const money = Number(this.analysisMoneyValue);
        const bid = this.G.chosenPowerPlant ? this.G.players[target].bid : 0;
        return Number.isSafeInteger(money) && money >= Math.max(0, bid || 0) && money <= MAX_ANALYSIS_MONEY;
    }

    openAnalysisMoney(target: number) {
        if (!this.canEditAnalysisMoney() || !this.G?.players[target]) return;
        this.analysisMoneyReturnFocus = document.activeElement;
        this.analysisMoneyTarget = target;
        this.analysisMoneyValue = String(this.G.players[target].money);
        this.analysisMoneyError = '';
        this.$nextTick(() => (this.$refs.analysisMoneyInput as HTMLInputElement)?.focus());
    }

    closeAnalysisMoney() {
        this.cancelAnalysisMoney();
        // BGS may report a failed change only in its own UI, without a move result.
        // Explicit recovery requests its cached authoritative view; do not retry or
        // unlock locally. A later successful edit still arrives through normal state updates.
        if (this.analysisMoneyPending) this.emitter.emit('fetchState');
    }

    cancelAnalysisMoney() {
        this.analysisMoneyTarget = null;
        this.analysisMoneyError = '';
        this.$nextTick(() => (this.analysisMoneyReturnFocus as HTMLElement)?.focus?.());
    }

    trapAnalysisMoneyFocus(event: KeyboardEvent) {
        const form = this.$refs.analysisMoneyForm as HTMLElement;
        const controls = Array.from(form.querySelectorAll<HTMLElement>('input:not(:disabled), button:not(:disabled)'));
        const first = controls[0],
            last = controls[controls.length - 1];
        if (event.shiftKey && document.activeElement === first) {
            event.preventDefault();
            last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
            event.preventDefault();
            first.focus();
        }
    }

    saveAnalysisMoney() {
        if (!this.canEditAnalysisMoney() || !this.validAnalysisMoney) return;
        this.analysisMoneyPending = true;
        this.$nextTick(() =>
            (this.$refs.analysisMoneyForm as HTMLElement)
                ?.querySelector<HTMLButtonElement>('button[type="button"]')
                ?.focus()
        );
        // Wrapper-only command: never simulate it or mix it into the tentative turn.
        this.emitter.emit('move', [
            {
                name: 'SetAnalysisMoney',
                data: {
                    player: this.analysisMoneyTarget,
                    money: Number(this.analysisMoneyValue),
                },
            },
        ]);
    }

    onAnalysisMoneyResult(result: { ok: boolean; move?: unknown }) {
        if (!this.analysisMoneyPending || result.ok) return;
        const moves = result.move;
        if (!Array.isArray(moves) || !moves.some((move) => move.name === 'SetAnalysisMoney')) return;
        this.analysisMoneyPending = false;
        this.analysisMoneyError = 'Analysis money update failed. Please try again.';
    }

    get autoPassSetting(): string {
        if (this.G?.phase === Phase.Resources) return 'autoPassResources';
        if (this.G?.phase === Phase.Building) return 'autoPassBuilding';
        return 'autoPassBids';
    }

    get showAutoPass(): boolean {
        return !!this.G && this.reserveAutoPass && [Phase.Auction, Phase.Resources, Phase.Building].includes(this.G.phase);
    }

    // Reserve the own-player preference row across phases, even when no setting
    // applies. Hiding its control must not move the map or subsequent boards.
    get reserveAutoPass(): boolean {
        return (
            !!this.G &&
            !this.tutorialMove &&
            !this.preferences.analysis &&
            this.player != null &&
            !!this.G?.players[this.player] &&
            (!!this.G.options.showMoney || this.settings !== null)
        );
    }
    get canEditAuctionSettings(): boolean {
        return (
            this.showAutoPass &&
            !this.G?.options.showMoney &&
            this.settings !== null &&
            !this.paused &&
            !this.roundPlan &&
            !this.interactionDisabled &&
            !this.gameIsOver
        );
    }
    toggleAutoPass() {
        if (this.canEditAuctionSettings)
            this.emitter.emit('update:setting', { name: this.autoPassSetting, value: !this.settings?.[this.autoPassSetting] });
    }

    @Prop()
    @ProvideReactive()
    preferences!: Preferences;

    @Provide()
    ui: UIData = {
        waitingAnimations: 0,
    };

    paused = false;
    /** The house skin picker (under your house button on the board options' second row). */
    housePickerOpen = false;
    private stopHousePickerWatch: (() => void) | null = null;

    /**
     * While the picker is open, a press anywhere outside it closes it, the chat and journal too (inside the board, the
     * picker's own backdrop catches the tap, so it closes without also building or bidding).
     */
    @Watch('housePickerOpen')
    onHousePickerOpen(open: boolean) {
        this.stopHousePickerWatch?.();
        this.stopHousePickerWatch = null;
        if (!open) return;
        const onDown = (event: Event) => {
            const target = event.target as Element | null;
            if (target?.closest?.('.house-look-picker, [data-board-control="house-look"]')) return;
            this.housePickerOpen = false;
        };
        document.addEventListener('pointerdown', onDown, true);
        this.stopHousePickerWatch = () => document.removeEventListener('pointerdown', onDown, true);
    }

    // Set once the platform has served a finished game, and never cleared.
    // Reactive on purpose: `_futureState` is not, and the money gate has to
    // re-evaluate as the replay scrubber steps through the game.
    gameIsOver = false;

    // Middle East: the Step 3 card's two draws, shown under the status bar for a few
    // seconds as they happen (#183). Counted, so a refresh, the replay or an undo that
    // brings the same draw back never shows it again.
    stepCardNotice: string | null = null;
    private stepCardDrawsSeen: number | null = null;
    private stepCardNoticeTimer: ReturnType<typeof setTimeout> | null = null;

    private noticeStepCardDraws(state: GameState) {
        const draws = state.log.filter(
            (item) =>
                item.type == 'event' &&
                (item.event == MIDDLE_EAST_STEP3_CARD_FIRST || item.event == MIDDLE_EAST_STEP3_CARD_SECOND)
        );
        if (this.stepCardDrawsSeen !== null && draws.length > this.stepCardDrawsSeen) {
            const last = draws[draws.length - 1];
            this.stepCardNotice = last.type == 'event' ? last.event : null;
            this.placeStepCardNotice();
            if (this.stepCardNoticeTimer) clearTimeout(this.stepCardNoticeTimer);
            this.stepCardNoticeTimer = setTimeout(() => (this.stepCardNotice = null), STEP_CARD_NOTICE_MS);
        }
        this.stepCardDrawsSeen = Math.max(this.stepCardDrawsSeen ?? 0, draws.length);
    }

    // Where the zoom hint shows: just under the house-count track, from its left edge. If the
    // track is scrolled out of view, the stylesheet's place under the status bar stands.
    stepCardNoticeAt: { left: number; top: number } | null = null;
    private placeStepCardNotice() {
        this.stepCardNoticeAt = null;
        const bar = this.$el?.querySelector?.('.statusBar');
        const track = (this.$refs.slotCityCount as SVGGraphicsElement | undefined)?.getBoundingClientRect?.();
        if (!bar || !track || !(track.width > 0)) return;
        const barBox = bar.getBoundingClientRect();
        const top = track.bottom - barBox.bottom + 6;
        if (top < 8 || track.bottom > window.innerHeight - 40) return;
        this.stepCardNoticeAt = { left: Math.max(8, track.left - barBox.left), top: barBox.height + top };
    }

    @Provide()
    communicator: EventEmitter = new EventEmitter();

    @ProvideReactive()
    G?: GameState | null = null;
    _futureState?: GameState;

    colorText = colorText;

    defaultPlayerColors = ['limegreen', 'mediumorchid', 'red', 'dodgerblue', 'yellow', 'brown'];

    // Colors indexed by player id: BGS preferences, then drafted colors, then defaults.
    get playerColors() {
        return resolvePlayerColors(this.defaultPlayerColors, this.G?.players ?? [], this.preferences, this.player);
    }

    animationQueue: Array<Function> = [];

    endScoreVisible = false;
    spendingVisible = false;
    // Plants bought and average turn order per seat, from one replay of the finished game (Game Stats table).
    gameReplayStats: { logLength: number; stats: ReplayStats | null } | null = null;
    rulesVisible = false;

    totalBid: number = 0;

    confirmMessage = '';
    confirmVisible = false;

    discardedPowerPlant: PowerPlant | null = null;
    discardVisible: boolean = false;
    resourcesToDiscard: { name: string; max: number; value: string }[] = [];

    freeJumpCity: City | null = null;
    freeJumpNormalPrice: number | null = null;
    freeJumpSlotPrice: number = 0;
    freeJumpVisible: boolean = false;

    // When set, the sole-remaining-buyer confirmation dialog is showing for this plant.
    soleBuyerPlant: PowerPlant | null = null;

    disablePass: boolean = false;
    private automaticPoweringRound = '';

    get buildingPowerCapacity() {
        if (
            this.G?.phase !== Phase.Building ||
            this.player === undefined ||
            !this.G.currentPlayers.includes(this.player)
        )
            return undefined;
        const player = this.G.players[this.player];
        if (!player) return undefined;
        // ParisCustom: a plant bought this round from Step 2 waits for its permit and adds nothing yet.
        const plants = player.powerPlants.filter((plant) => !awaitsPermit(player, plant));
        return (
            plants.reduce((total, plant) => total + plant.citiesPowered, 0) +
            // SwitzerlandCustom: +1 per green plant, up to the Alpine cities owned.
            (this.G.map ? Math.min(alpineCitiesOwned(this.G, player), plants.filter(alpineEligible).length) : 0)
        );
    }

    get poweringPlayer() {
        return this.G?.phase === Phase.Bureaucracy &&
            this.player !== undefined &&
            !this.paused &&
            !this.tutorialMove &&
            !this.preferences.analysis &&
            !this.roundPlan
            ? this.G.players[this.player]
            : null;
    }
    get poweringCount() {
        return this.poweringPlayer ? poweredCities(this.G!, this.poweringPlayer) : undefined;
    }
    get poweringIncome() {
        return this.poweringPlayer
            ? powerIncome(this.G!, { ...this.poweringPlayer, citiesPowered: this.poweringCount! })
            : undefined;
    }
    get poweringSubmitting() {
        return this.G?.phase === Phase.Bureaucracy && this.turnMoves.some((move) => move.name === MoveName.Pass);
    }
    get automaticPoweringKey() {
        return this.poweringPlayer &&
            this.canMove() &&
            !this.paused &&
            !this.tutorialMove &&
            !this.preferences.analysis &&
            !this.roundPlan &&
            this.committedState &&
            !this.poweringSubmitting
            ? `${this.G!.round}:${this.player}`
            : '';
    }
    @Watch('automaticPoweringKey')
    startAutomaticPowering(key: string) {
        if (!key || key === this.automaticPoweringRound) return;
        this.automaticPoweringRound = key;
        const activated = this.activateFreePlants(false);
        if (canAutoFinishPowering(this.G!, this.player!)) this.pass();
        else if (activated) this.emitter.emit('move', [...this.turnMoves]);
    }
    activateFreePlants(submit = true) {
        if (
            !this.G ||
            this.player === undefined ||
            this.paused ||
            this.tutorialMove ||
            this.preferences.analysis ||
            this.roundPlan
        )
            return;
        const before = this.turnMoves.length;
        for (const move of freePlantMoves(this.G, this.player)) this.sendMove(move, false);
        const activated = this.turnMoves.length > before;
        if (activated && submit) this.emitter.emit('move', [...this.turnMoves]);
        return activated;
    }

    @Ref() powerPlantMarket!: PowerPlantMarket;
    @Ref() playerOrder!: PlayerOrder;
    @Ref() cityCount!: CityCount;
    @Ref() map!: Map;
    @Ref() resources!: Resources;

    // Tentative-turn buffer: the moves of the current, not-yet-committed turn. The
    // full buffer is (re)sent to the platform on every action and replayed
    // server-side from the last committed state; undo simply shortens it.
    turnMoves: Move[] = [];

    /** Why the last local replay stopped, if it did — see `engineRefusedIt`. */
    private lastReplayFailure: unknown;

    // Last committed state received from the platform. Undo replays the shortened
    // turn buffer from this state; when the buffer empties, the preview resets to it
    // without any server call (the platform's saved state IS the turn start).
    editingBid: string | null = null;
    replacementBid = 0;
    // The draw pile's information panel, opened from its (i) button.
    deckInfoOpen = false;
    get revisableBid(): string | undefined {
        return !this.analysisMoneyPending &&
            this.analysisMoneyTarget === null &&
            !this.paused &&
            !this.interactionDisabled &&
            !this.roundPlan &&
            this.G &&
            this.player !== undefined
            ? bidRevision(this.G, this.player)
            : undefined;
    }
    get changingBid(): boolean {
        return !!this.editingBid && this.editingBid === this.revisableBid;
    }
    get revisionBids(): number[] {
        return this.revisableBid ? availableMoves(this.G!, this.G!.players[this.player!])[MoveName.Bid] || [] : [];
    }
    get canChangePowering(): boolean {
        return !!(
            !this.analysisMoneyPending &&
            this.analysisMoneyTarget === null &&
            !this.paused &&
            !this.interactionDisabled &&
            !this.roundPlan &&
            this.G &&
            this.player !== undefined &&
            canReopenPowering(this.G, this.player)
        );
    }
    editBid() {
        this.editingBid = this.revisableBid || null;
        this.replacementBid = Math.max(this.revisionBids[0] || 0, this.G!.players[this.player!].bid);
    }
    replaceBid(pass: boolean) {
        if (
            !this.revisableBid ||
            this.editingBid !== this.revisableBid ||
            (!pass && !this.revisionBids.includes(this.replacementBid))
        )
            return;
        this.emitter.emit('move', [
            {
                name: pass ? MoveName.Pass : MoveName.Bid,
                data: pass ? true : this.replacementBid,
                revision: this.revisableBid,
                time: Date.now(),
            },
        ]);
        this.editingBid = null;
    }
    get canUsePhaseButton(): boolean {
        if (this.changingBid) return this.player !== this.G!.auctioningPlayer;
        return !!this.revisableBid || this.canChangePowering || this.canPass();
    }
    get highlightPhaseButton(): boolean {
        if (!this.canUsePhaseButton) return false;
        if (this.phaseButtonAction !== 'skip') return true;
        if (this.changingBid) return this.revisionBids.length === 0;
        const moves = this.G?.players[this.player!]?.availableMoves;
        if (this.G?.phase === Phase.Resources) return !moves?.[MoveName.BuyResource]?.length;
        if (this.G?.phase === Phase.Building) return !moves?.[MoveName.Build]?.length;
        if (this.G?.phase === Phase.Bureaucracy) return !moves?.[MoveName.UsePowerPlant]?.length;
        return !moves?.[MoveName.Bid]?.length && !moves?.[MoveName.ChoosePowerPlant]?.length;
    }
    get phaseButtonText(): string {
        if (this.changingBid) return 'Pass bid';
        if (this.revisableBid) return 'Edit bid';
        if (this.canChangePowering) return 'Edit powering';
        if (this.tutorialMove || this.roundPlan) return 'Done';
        switch (this.G?.phase) {
            case Phase.Auction:
                return this.G?.chosenPowerPlant ? 'Pass bid' : 'Skip auction';
            case Phase.Resources:
                return 'Finish buying';
            case Phase.Building:
                return 'Finish building';
            case Phase.Bureaucracy:
                return 'Finish powering';
            default:
                return 'Done';
        }
    }
    get phaseButtonAction(): string {
        if ((this.revisableBid && !this.changingBid) || this.canChangePowering) return 'edit';
        if (this.changingBid) return 'skip';
        if (this.G?.phase === Phase.Resources) return this.playerBoughtResourceThisTurn() ? 'finish' : 'skip';
        if (this.G?.phase === Phase.Building) return this.playerBuiltCityThisTurn() ? 'finish' : 'skip';
        if (this.G?.phase === Phase.Bureaucracy) return this.playerActivatedPlantThisTurn() ? 'finish' : 'skip';
        if (this.tutorialMove || this.roundPlan) return 'finish';
        return this.G?.phase === Phase.Auction ? 'skip' : 'finish';
    }
    get phaseButtonIcon(): string {
        switch (this.G?.phase) {
            case Phase.Auction:
                return 'auction';
            case Phase.Resources:
                return 'resources';
            case Phase.Building:
                return 'building';
            case Phase.Bureaucracy:
                return 'powering';
            default:
                return 'done';
        }
    }
    usePhaseButton() {
        if (!this.canUsePhaseButton) return;
        if (this.changingBid) this.replaceBid(true);
        else if (this.revisableBid) this.editBid();
        else if (this.canChangePowering) this.reopenPowering();
        else this.checkPass();
    }
    reopenPowering() {
        if (this.canChangePowering)
            this.emitter.emit('move', [{ name: MoveName.ReopenPowering, data: this.G!.round, time: Date.now() }]);
    }

    committedState: GameState | null = null;

    roundPlan: RoundPlan | null = null;
    planningBase: GameState | null = null;
    planningError = '';
    pendingPlanId = '';
    pendingPlanIsCancel = false;
    pendingPlanTimer: ReturnType<typeof setTimeout> | undefined;
    /** Plants known to sit under the deck, the very bottom card last, in games with the option for it. */
    get deckBottom(): PowerPlant[] {
        return this.G?.options.showDeckBottom ? deckBottomPlants(this.G) : [];
    }

    /** After the Step 3 shuffle the bottom plants are still in the deck, but in no known place. */
    get deckShuffled(): boolean {
        return !!this.G && deckBottomShuffled(this.G);
    }

    get hasDeckInfo(): boolean {
        return this.G?.options.variant == 'recharged' || this.deckBottom.length > 0;
    }

    get canPlanRound(): boolean {
        return (
            !this.preferences.analysis &&
            !this.tutorialMove &&
            !this.paused &&
            !this.interactionDisabled &&
            !this.analysisMoneyPending &&
            this.analysisMoneyTarget === null &&
            this.player != undefined &&
            !!this.committedState &&
            !!nextPlanningPhase(this.committedState, this.player)
        );
    }
    get canPreparePremoves(): boolean {
        return (
            !this.preferences.analysis &&
            !!this.committedState &&
            this.player != null &&
            canQueuePhases(this.committedState, this.player, [])
        );
    }
    get hasPlanPanel(): boolean {
        return !!(this.roundPlan || this.planningError || this.pendingPlanId);
    }
    get myPhaseQueue() {
        return this.preferences.analysis ? undefined : this.committedState?.automation?.plans[this.player!];
    }
    get queuedMoveCount(): number {
        return (this.myPhaseQueue?.phases || []).reduce(
            // An otherwise empty phase still queues the decision to finish it.
            (count, phase) => count + Math.max(1, phase.moves.filter((move) => move.name !== MoveName.Pass).length),
            0
        );
    }
    get planningChanged(): boolean {
        if (!this.roundPlan || !this.planningBase || !this.committedState) return false;
        const base = this.planningBase,
            live = this.committedState;
        return (
            base.round !== live.round ||
            base.phase !== live.phase ||
            base.log.length !== live.log.length ||
            JSON.stringify(base.players[this.player!]) !== JSON.stringify(live.players[this.player!])
        );
    }
    get canQueueRound(): boolean {
        if (
            !this.roundPlan ||
            !this.committedState ||
            this.pendingPlanId ||
            this.turnMoves.length ||
            this.roundPlan.state.round !== this.committedState.round
        )
            return false;
        const phases = completedPhases(this.roundPlan, this.currentFuelCap);
        return (
            phases.length > 0 &&
            !isEqual(phases, this.myPhaseQueue?.phases) &&
            canQueuePhases(this.committedState, this.player!, phases)
        );
    }
    // The most queued fuel may cost; null follows today's cost.
    fuelCap: number | null = null;
    /** The plan is buying fuel now, so the 0 / Power / Double Power buttons apply. */
    get fuelPhase(): boolean {
        return !!this.roundPlan && !this.roundPlan.finished && this.roundPlan.state.phase === Phase.Resources;
    }
    get fuelPlanned(): boolean {
        return !!this.roundPlan?.entries.some((e) => e.phase === Phase.Resources);
    }
    /** What the planned fuel costs at today's prices. */
    get fuelCost(): number {
        if (!this.roundPlan || !this.planningBase || !this.fuelPlanned) return 0;
        try {
            return plannedFuelCost(this.planningBase, this.roundPlan);
        } catch {
            return 0;
        }
    }
    /** The cap sent with queued fuel: what the player typed, never below today's cost. */
    get currentFuelCap(): number {
        return Math.max(this.fuelCost, Number.isFinite(this.fuelCap) ? this.fuelCap! : 0);
    }
    planFuelTarget(target: FuelTarget) {
        if (!this.roundPlan || !this.planningBase || !this.fuelPhase) return;
        try {
            this.roundPlan = planFuel(this.planningBase, this.roundPlan, target);
            this.fuelCap = null;
            this.planningError = '';
            this.showPlan();
        } catch (error) {
            this.planningError = String(error instanceof Error ? error.message : error);
        }
    }
    get planPlaysNow(): boolean {
        return (
            !!this.roundPlan &&
            !!this.committedState?.currentPlayers.includes(this.player!) &&
            completedPhases(this.roundPlan, this.currentFuelCap)[0]?.phase === this.committedState.phase
        );
    }
    get queueHint(): string {
        if (this.roundPlan && this.committedState && this.roundPlan.state.round !== this.committedState.round)
            return 'The round ended. Start a new simulation.';
        return '';
    }
    startPlanning() {
        if (!this.canPlanRound) return;
        try {
            const base = this.roundPlan ? this.committedState! : this.G!;
            this.planningBase = copyState(base);
            this.roundPlan = powerFreePlants(startRoundPlan(base, this.player!));
            this.planningError = '';
            this.showPlan();
        } catch (error) {
            this.planningError = String(error instanceof Error ? error.message : error);
        }
    }
    showPlan() {
        this.confirmVisible = this.discardVisible = this.freeJumpVisible = false;
        this.soleBuyerPlant = null;
        this.G = null;
        this.replaceState(this.roundPlan!.state, false, false);
    }
    stopPlanning() {
        this.roundPlan = null;
        this.planningBase = null;
        this.planningError = '';
        this.G = null;
        this.replaceState(this.turnMoves.length ? this.replayTurnBuffer() : this.committedState!, false, false);
    }
    undoPlan() {
        if (!this.roundPlan?.entries.length) return;
        this.roundPlan = replayRoundPlan(
            this.planningBase!,
            this.player!,
            entriesAfterUndo(this.roundPlan.entries),
            this.roundPlan.startPhase
        );
        this.planningError = '';
        this.showPlan();
    }
    submitRoundPlan() {
        if (!this.canQueueRound) return;
        this.sendPhasePlan(completedPhases(this.roundPlan!, this.currentFuelCap));
    }
    cancelPhasePlan() {
        this.sendPhasePlan([], true);
    }
    sendPhasePlan(phases: PhasePlan[], cancelling = false) {
        if (this.pendingPlanId || !this.committedState) return;
        const request: PremoveCommand = {
            type: 'premoves',
            round: this.committedState.round,
            revision: this.myPhaseQueue?.revision || 0,
            requestId: crypto.randomUUID(),
            phases,
        };
        this.pendingPlanId = request.requestId;
        this.pendingPlanIsCancel = cancelling;
        this.planningError = '';
        this.emitter.emit('premoves', request);
        this.pendingPlanTimer = setTimeout(() => {
            if (this.pendingPlanId) {
                this.pendingPlanId = '';
                this.planningError = 'The queue was not confirmed. Refresh the live game before trying again.';
                this.emitter.emit('fetchState');
            }
        }, 12000);
    }
    viewQueuedPlan() {
        if (!this.myPhaseQueue?.phases.length) return;
        this.startPlanning();
        try {
            // Viewing a powering-only queue must not add a queued pass through building.
            this.roundPlan = startRoundPlan(this.planningBase!, this.player!, this.myPhaseQueue.phases[0].phase);
            for (const phase of this.myPhaseQueue.phases) {
                for (const move of phase.moves) this.roundPlan = planMove(this.roundPlan!, move);
            }
            this.showPlan();
        } catch (error) {
            this.planningError = 'The live board changed: ' + String(error instanceof Error ? error.message : error);
            this.showPlan();
        }
    }

    @Watch('state', { immediate: true })
    onStateChanged(state: GameState) {
        if (state && state.newTurn !== false) {
            this.analysisMoneyPending = false;
            if (this.analysisMoneyTarget !== null) this.cancelAnalysisMoney();
        }
        if (this.tutorialMove) {
            // Tutorial moves are individual engine checkpoints, not server turn buffers.
            // Rewinds must also clear temporary UI selections from a later step.
            this.turnMoves = [];
            this.G = null;
            this.confirmVisible = this.discardVisible = this.endScoreVisible = false;
            this.soleBuyerPlant = null;
            this.totalBid = 0;
            this.replaceState(state);
            return;
        }
        if (state && state.newTurn !== false) {
            // BGS answers "Undo my move" with the earlier committed state.
            this.undoRequested = false;
            if (this.undoRequestTimer) clearTimeout(this.undoRequestTimer);
            if (takesBackOwnMoves(this.committedState ? this.committedState.log : null, state, this.player)) {
                this.abandonLocalTurn();
            }
        }
        if (
            state &&
            state.newTurn !== false &&
            this.pendingPlanId &&
            state.automation?.plans[this.player!]?.requestId === this.pendingPlanId
        ) {
            this.pendingPlanId = '';
            if (this.pendingPlanTimer) clearTimeout(this.pendingPlanTimer);
            if (!this.pendingPlanIsCancel) {
                this.roundPlan = null;
                this.planningBase = null;
            }
        }
        if (this.roundPlan) {
            if (state && state.newTurn !== false) {
                this.committedState = copyState(state);
                this._futureState = state;
            }
            return;
        }
        if (state && state.newTurn !== false) {
            // Committed state. Usually this clears the turn buffer (our own turn came
            // back committed), but during the simultaneous Bureaucracy phase it can be
            // ANOTHER player's commit landing while our turn is still tentative — then
            // our buffer must be REBASED onto the new state, not discarded.
            const previousLog: LogItem[] | null = this.committedState ? this.committedState.log : null;
            this.committedState = JSON.parse(JSON.stringify(state));

            if (this.turnMoves.length > 0) {
                this.turnMoves = rebaseTurnBuffer(this.committedState!, previousLog, this.turnMoves, this.player);
            }

            if (this.turnMoves.length > 0) {
                // Preview the rebased buffer locally (dropping any move the new base
                // no longer allows) and re-send it so the server echoes the matching
                // tentative state.
                const preview = this.replayTurnBuffer();
                if (this.turnMoves.length > 0) {
                    this.emitter.emit('move', [...this.turnMoves]);
                    // Only show the preview while it is still tentative. A rebased
                    // buffer ending in a COMMITTING move (e.g. Bureaucracy
                    // [UsePowerPlant, Pass] racing another player's commit) replays
                    // hidden outcomes (deck draws, upkeep) on the STRIPPED committed
                    // state — empty deck, secret seed — so its preview would flash
                    // bogus results. Fall through to the new committed base instead;
                    // the server's echo of the real committed result of the re-sent
                    // buffer lands next and clears the buffer via the rebase above.
                    if (preview.newTurn === false) {
                        // The replay scrubber still needs the newest committed state
                        this._futureState = state;
                        this.replaceState(preview, false);
                        return;
                    }
                }
            }
        } else if (state && !matchesTurnBuffer(state, this.committedState, this.turnMoves, this.player)) {
            // Stale tentative echo: server responses can arrive after the buffer has
            // changed (a move was undone — possibly down to an empty buffer, which
            // re-emits nothing — or another move was made before the echo landed).
            // Applying it would transiently show a phantom or regressed move; the
            // echo for the current buffer (if any) will follow, so just drop this one.
            return;
        }

        this.replaceState(state);
    }

    /**
     * Replays the turn buffer on the last committed state (dropping any move the
     * engine now rejects — possible after a rebase) and returns the preview.
     */
    replayTurnBuffer(): GameState {
        const { state, applied, failure } = replayBuffer(this.committedState!, this.turnMoves, this.player!);
        this.turnMoves = applied;
        this.lastReplayFailure = failure;
        return state;
    }

    replaceState(state: GameState, replaceState = true, playSound = true) {
        if (replaceState) {
            this._futureState = state;
        }

        // Remember that the platform has served us a finished game. The replay
        // scrubber renders reconstructed MID-game states, whose own `ended()` is
        // false however long ago the game finished, so it cannot be asked. See
        // `moneyIsPublic`.
        // `state` is null until the platform posts the first one: launch() mounts
        // the viewer with `state: null` and the immediate `@Watch('state')` fires
        // at mount, so this runs once with null (hard refresh / first load) and
        // must not dereference it.
        if (replaceState && state && ended(state)) {
            this.gameIsOver = true;
        }
        if (replaceState && state && !this.tutorialMove) {
            this.noticeStepCardDraws(state);
        }

        // if player is selecting resources, keep the state
        let player: any;
        if (this.player != null) {
            if (this.G && this.G.players && this.G.players[this.player].resourcesUsed.some((r) => r == null)) {
                player = {
                    coalLeft: this.G.players[this.player].coalLeft,
                    oilLeft: this.G.players[this.player].oilLeft,
                    garbageLeft: this.G.players[this.player].garbageLeft,
                    resourcesUsed: this.G.players[this.player].resourcesUsed,
                };
            }
        }

        this.G = JSON.parse(JSON.stringify(state));

        if (player) {
            Object.assign(this.G!.players![this.player!], player);
        }

        if (this.G) {
            // workaround: refs are not set the first time
            this.$nextTick(() => {
                this.powerPlantMarket.createPieces(this.G!);
                this.playerOrder.createPieces(this.G!);
                this.cityCount.createPieces(this.G!);
                this.map.createPieces(this.G!);
                // Absent while the portrait layout is showing the box market instead.
                this.resources?.createPieces(this.G!);
                // Pieces are added imperatively, so the groups only reach their
                // final size here — the portrait layout must measure after this,
                // not on the state change that triggered it.
                this.scheduleRelayout();
            });
        }
    }

    @Watch('ui.waitingAnimations')
    updateUI() {
        if (this.ui.waitingAnimations > 0) {
            return;
        }

        if (this.animationQueue.length > 0) {
            this.animationQueue.shift()!();
            setTimeout(() => this.updateUI());
            return;
        }

        // Pieces have finished moving, so the groups are at their settled size.
        this.scheduleRelayout();
    }

    checkPass() {
        if (this.G && this.player != null && !this.G.chosenPowerPlant) {
            const player = this.G.players[this.player];
            if (player && player.availableMoves && Object.keys(player.availableMoves).length > 1) {
                if (
                    this.G.phase == Phase.Bureaucracy &&
                    player.powerPlantsNotUsed.length > 0 &&
                    Object.keys(player.availableMoves).includes('UsePowerPlant') &&
                    !this.canPowerAllCitiesWithUsedPlants(player)
                ) {
                    this.confirmMessage = 'Are you sure you want to pass? You have unused power plants!';
                    this.confirmVisible = true;
                    return;
                }
                if (this.G.phase == Phase.Resources && !this.canPowerAllPlants(player)) {
                    // India's resource market is restrictive (per-step price caps,
                    // price tiers, one purchase at a time), so a player often can't
                    // buy enough even when trying. Only warn there when they bought
                    // nothing this turn — buying some but not enough is a deliberate
                    // choice, not a slip.
                    if (this.G.map.name !== 'India' || !this.playerBoughtResourceThisTurn()) {
                        this.confirmMessage =
                            'Are you sure you want to skip buying resources without enough to power all your plants?';
                        this.confirmVisible = true;
                        return;
                    }
                }

                if (
                    this.G.phase != Phase.Bureaucracy ||
                    // ParisCustom: plants waiting for their permit were never available, so they don't count as used.
                    player.powerPlantsNotUsed.length ==
                        player.powerPlants.filter((p) => !awaitsPermit(player, p)).length
                ) {
                    const lastMove = this.G.log[this.G.log.length - 1] as LogMove;
                    if (lastMove.player != this.player || lastMove.move.name == MoveName.Pass) {
                        switch (this.G.phase) {
                            case Phase.Auction:
                                this.confirmMessage = 'Are you sure you want to skip auctions?';
                                break;
                            case Phase.Resources:
                                this.confirmMessage = 'Are you sure you want to skip buying resources?';
                                break;
                            case Phase.Building:
                                this.confirmMessage = 'Are you sure you want to skip building?';
                                break;
                            case Phase.Bureaucracy:
                                this.confirmMessage = "Are you sure you want to pass? You didn't use any power plant!";
                                break;
                            default:
                                this.confirmMessage = 'Are you sure you want to pass?';
                        }

                        this.confirmVisible = true;
                        return;
                    }
                }
            }
        }

        this.pass();
    }

    confirmPass() {
        this.confirmVisible = false;
        this.pass();
    }

    pass() {
        this.sendMove({ name: MoveName.Pass, data: true });
    }

    undo() {
        if (this.roundPlan) {
            this.undoPlan();
            return;
        }
        if (this.paused || this.turnMoves.length === 0 || !this.committedState) {
            return;
        }

        // Undo one unconfirmed action at a time, regardless of legacy saved preferences.
        this.turnMoves.pop();

        if (this.turnMoves.length > 0) {
            // Preview the shortened turn locally and re-send it so the server echoes
            // the matching tentative state.
            const preview = this.replayTurnBuffer();
            this.emitter.emit('move', [...this.turnMoves]);
            this.replaceState(preview, false);
        } else {
            // Empty buffer: nothing to send — nothing was ever persisted for this
            // turn, so the last committed state IS the turn start.
            this.replaceState(this.committedState, false);
        }
        this.activateFreePlants();
    }

    /** The board's Undo button: cancels a bid edit, or takes back buffered moves. */
    useUndoButton() {
        // Either can leave nothing to undo locally, and "Undo my move" then takes the
        // button's place at once: the second click of a double click must not reach it.
        this.recentLocalUndo = true;
        if (this.recentLocalUndoTimer) clearTimeout(this.recentLocalUndoTimer);
        this.recentLocalUndoTimer = setTimeout(() => (this.recentLocalUndo = false), 1000);
        if (this.changingBid) this.editingBid = null;
        else this.undo();
    }

    // Clock-driven paint for timed host undo; never infer expiry from a stale render.
    undoNow = Date.now();
    private undoCountdownTimer: ReturnType<typeof setTimeout> | undefined;

    @Watch('undoExpiresAt', { immediate: true })
    @Watch('undoAvailable')
    updateUndoCountdown() {
        if (this.undoCountdownTimer) clearTimeout(this.undoCountdownTimer);
        this.undoCountdownTimer = undefined;
        this.undoNow = Date.now();
        if (!this.undoAvailable || this.undoExpiresAt === null) return;
        const delay = nextCountdownTickMs(this.undoExpiresAt, this.undoNow);
        if (delay !== null) this.undoCountdownTimer = setTimeout(() => this.updateUndoCountdown(), delay);
    }

    get undoCountdown(): number | null {
        const seconds = remainingUndoSeconds(
            { available: this.undoAvailable, expiresAt: this.undoExpiresAt },
            this.undoNow
        );
        return seconds && seconds > 0 ? seconds : null;
    }

    // An "Undo my move" request is on its way to BGS.
    undoRequested = false;
    private undoRequestTimer: ReturnType<typeof setTimeout> | undefined;
    // The board's Undo was just used, see `useUndoButton`.
    recentLocalUndo = false;
    private recentLocalUndoTimer: ReturnType<typeof setTimeout> | undefined;
    // Changing it remounts drafts kept in child components (the bid calculator).
    draftKey = 0;

    /**
     * BGS's async handoff takes back the player's last SAVED move and sends the
     * earlier state. Solo games are untimed; multiplayer offers can have a deadline.
     * The turn in progress only lives in this viewer's buffer and the board's Undo takes it back, so BGS's undo is
     * offered in that button's place once nothing is left to undo locally. Never while
     * replaying, analysing, planning or spectating, nor while a move, premove or undo
     * request is on its way. A method, like the other checks: preferences such as
     * `analysis` arrive as plain properties that a cached computed would not see change.
     */
    canUndoMove(): boolean {
        return (
            isPlatformUndoActive({ available: this.undoAvailable, expiresAt: this.undoExpiresAt }, this.undoNow) &&
            !!this.G &&
            this.player != undefined &&
            !!this.G.players[this.player] &&
            !this.paused &&
            !this.interactionDisabled &&
            !this.tutorialMove &&
            !this.preferences.analysis &&
            !this.roundPlan &&
            !this.pendingPlanId &&
            !this.changingBid &&
            !this.poweringSubmitting &&
            !this.undoRequested &&
            !this.recentLocalUndo &&
            !this.canUndo()
        );
    }

    undoMove() {
        if (!this.canUndoMove() || !isPlatformUndoActive({ available: this.undoAvailable, expiresAt: this.undoExpiresAt })) return;
        this.undoRequested = true;
        if (this.undoRequestTimer) clearTimeout(this.undoRequestTimer);
        // BGS answers with the earlier state; offer the control again if it never does.
        this.undoRequestTimer = setTimeout(() => (this.undoRequested = false), 10000);
        this.emitter.emit('undo');
    }

    /**
     * Forget what was prepared on a position that no longer exists: the turn buffer, a bid
     * being edited, open choice dialogs, a hybrid plant's fuel choice (kept in G, see
     * `replaceState`) and the bid dialled into the calculator.
     */
    abandonLocalTurn() {
        this.turnMoves = [];
        this.editingBid = null;
        this.confirmVisible = this.discardVisible = this.freeJumpVisible = false;
        this.discardedPowerPlant = null;
        this.freeJumpCity = null;
        this.soleBuyerPlant = null;
        this.draftKey++;
        // A round plan keeps showing its own board; the live one is rebuilt on return.
        if (!this.roundPlan) this.G = null;
    }

    choosePowerPlant(powerPlant: PowerPlant) {
        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        if (!(availableMoves.ChoosePowerPlant && availableMoves.ChoosePowerPlant.includes(powerPlant.number))) {
            return;
        }

        // When you are the only player who can still buy, choosing a plant buys it
        // outright at the minimum price (there is no one to bid against). Confirm the
        // purchase first so it isn't committed on a stray click — Cancel returns to the
        // market to pick a different plant or pass.
        if (this.isSoleBuyer()) {
            this.soleBuyerPlant = powerPlant;
            return;
        }

        this.sendMove({ name: MoveName.ChoosePowerPlant, data: powerPlant.number });
    }

    // True when it is the auction, it's this player's turn to choose a plant, and they
    // are the only remaining buyer — matching the engine's uncontested-purchase case.
    isSoleBuyer(): boolean {
        if (this.roundPlan) return false;
        if (!this.canMove() || this.G!.phase !== Phase.Auction || this.G!.chosenPowerPlant || !this.canChoose()) {
            return false;
        }
        const remaining = this.G!.players.filter((p) => !p.skipAuction && !p.isDropped);
        return remaining.length === 1 && remaining[0].id === this.player;
    }

    // Minimum price the sole buyer pays: the printed plant number, or $1 for the recharged
    // discount plant (the cheapest in the market) — mirrors the engine's minimum bid. The
    // shuffled decks number their extra copies 13.1 / 13.2, which still cost $13.
    soleBuyerPrice(): number {
        if (!this.soleBuyerPlant) return 0;
        const discounted =
            this.G!.options.variant === 'recharged' &&
            this.G!.plantDiscountActive &&
            this.G!.actualMarket[0]?.number === this.soleBuyerPlant.number;
        return discounted ? 1 : Math.floor(this.soleBuyerPlant.number);
    }

    confirmSoleBuyerPurchase() {
        if (this.soleBuyerPlant) {
            this.sendMove({ name: MoveName.ChoosePowerPlant, data: this.soleBuyerPlant.number });
        }
        this.soleBuyerPlant = null;
    }

    buyResource(payload: { resource: ResourceType; side?: 'north' | 'south'; fromStorage?: boolean }) {
        const data: { resource: ResourceType; side?: 'north' | 'south'; fromStorage?: boolean } = {
            resource: payload.resource,
        };
        if (payload.side) {
            data.side = payload.side;
        }
        if (payload.fromStorage) {
            data.fromStorage = payload.fromStorage;
        }
        this.sendMove({ name: MoveName.BuyResource, data });
    }

    /**
     * Take back a resource bought earlier in this same turn (#127): a market's empty
     * spaces are clickable while the buffer still holds a purchase from that source.
     *
     * This is not an engine undo — there is no Undo move any more (2.0.0). A tentative
     * turn lives only in this buffer, so a purchase is taken back by dropping it and
     * replaying the rest, exactly as `undo()` drops the last move. Removing a buy only
     * ever frees money and plant capacity, so the remaining buffer always replays.
     */
    unbuyResource(payload: { resource: ResourceType; side?: 'north' | 'south'; fromStorage?: boolean }) {
        if (this.roundPlan) {
            const entries = [...this.roundPlan.entries];
            const index = lastBuyIndex(
                entries.map((e) => e.move),
                payload
            );
            if (index >= 0 && this.roundPlan.state.phase === Phase.Resources) {
                entries.splice(index, 1);
                this.roundPlan = replayRoundPlan(this.planningBase!, this.player!, entries, this.roundPlan.startPhase);
                this.showPlan();
            }
            return;
        }
        if (this.paused || !this.committedState) {
            return;
        }

        const index = lastBuyIndex(this.turnMoves, payload);

        if (index < 0) {
            return;
        }

        this.turnMoves.splice(index, 1);

        if (this.turnMoves.length > 0) {
            const preview = this.replayTurnBuffer();
            this.emitter.emit('move', [...this.turnMoves]);
            this.replaceState(preview, false);
        } else {
            // Empty buffer: nothing to send — nothing was ever persisted for this turn,
            // so the last committed state IS the turn start.
            this.replaceState(this.committedState, false);
        }
    }

    /**
     * Cubes the turn buffer would give back, per source — how many of each market's
     * empty spaces are clickable.
     */
    get bufferedBuys(): Record<string, number> {
        return bufferedBuyCounts(
            this.roundPlan
                ? this.roundPlan.state.phase === Phase.Resources
                    ? this.roundPlan.entries.filter((e) => e.phase === Phase.Resources).map((e) => e.move)
                    : []
                : this.turnMoves
        );
    }

    bid(bid: number) {
        if (this.changingBid) {
            this.replacementBid = bid;
            this.replaceBid(false);
            return;
        }
        this.sendMove({ name: MoveName.Bid, data: bid });
    }

    build(city: City) {
        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;
        const buildMoves = availableMoves[MoveName.Build]!;
        const freeJumpMove = buildMoves.find((c) => c.name === city.name && c.freeJump);
        const normalMove = buildMoves.find((c) => c.name === city.name && !c.freeJump);

        if (freeJumpMove && normalMove) {
            // Player can choose: use the free jump or pay full price
            this.freeJumpCity = city;
            this.freeJumpSlotPrice = freeJumpMove.price;
            this.freeJumpNormalPrice = normalMove.price;
            this.freeJumpVisible = true;
        } else if (freeJumpMove && !normalMove) {
            // Only reachable via free jump — confirm before using it
            this.freeJumpCity = city;
            this.freeJumpSlotPrice = freeJumpMove.price;
            this.freeJumpNormalPrice = null;
            this.freeJumpVisible = true;
        } else {
            // Normal build, no free jump involved
            this.sendMove({ name: MoveName.Build, data: { name: city.name, price: normalMove!.price } });
        }
    }

    confirmFreeJump(useJump: boolean) {
        const city = this.freeJumpCity!;
        const currentPlayer = this.G!.players[this.player!];
        const buildMoves = currentPlayer.availableMoves![MoveName.Build]!;
        this.freeJumpVisible = false;
        this.freeJumpCity = null;
        if (useJump) {
            const freeJumpMove = buildMoves.find((c) => c.name === city.name && c.freeJump)!;
            this.sendMove({
                name: MoveName.Build,
                data: { name: city.name, price: freeJumpMove.price, freeJump: true },
            });
        } else {
            const normalMove = buildMoves.find((c) => c.name === city.name && !c.freeJump)!;
            this.sendMove({ name: MoveName.Build, data: { name: city.name, price: normalMove.price } });
        }
    }

    confirmDiscard() {
        const values = this.resourcesToDiscard.map((r) => parseInt(r.value));
        if (values.reduce((acc, cur) => acc + cur, 0) > 0) {
            this.sendMove({ name: MoveName.DiscardPowerPlant, data: this.discardedPowerPlant!.number, extra: values });
        } else {
            this.sendMove({ name: MoveName.DiscardPowerPlant, data: this.discardedPowerPlant!.number });
        }

        this.discardedPowerPlant = null;
        this.discardVisible = false;
    }

    // Discard check for players with a garbage/oil hybrid (alternate deck), whose
    // garbage and oil can sit in a shared tank: recompute storage without the
    // discarded plant and test whether what is left still fits.
    garbageOilDiscardInvalid(currentPlayer: Player) {
        const after: Player = {
            ...currentPlayer,
            powerPlants: currentPlayer.powerPlants.filter((pp) => pp.number != this.discardedPowerPlant!.number),
        };
        updatePlayerCapacity(after);

        const discarded = (name: string) =>
            parseInt(this.resourcesToDiscard.find((r) => r.name == name)?.value ?? '0') || 0;
        const coal = currentPlayer.coalLeft - discarded('Coal');
        const oil = currentPlayer.oilLeft - discarded('Oil');
        const garbage = currentPlayer.garbageLeft - discarded('Garbage');
        const uranium = currentPlayer.uraniumLeft - discarded('Uranium');

        return !canStoreFuel(after, coal, oil, garbage) || uranium > after.uraniumCapacity;
    }

    discardInvalid() {
        const currentPlayer = this.G!.players[this.player!];
        if (currentPlayer.garbageOilHybridCapacity) {
            return this.garbageOilDiscardInvalid(currentPlayer);
        }

        let hybridCapacityUsed;
        switch (this.discardedPowerPlant!.type) {
            case PowerPlantType.Coal:
                hybridCapacityUsed =
                    currentPlayer.hybridCapacity - this.discardedPowerPlant!.cost * 2 > 0
                        ? Math.max(0, currentPlayer.oilLeft - currentPlayer.oilCapacity)
                        : 0;
                return (
                    currentPlayer.coalCapacity +
                        currentPlayer.hybridCapacity -
                        this.discardedPowerPlant!.cost * 2 +
                        parseInt(this.resourcesToDiscard[0].value) <
                    currentPlayer.coalLeft + hybridCapacityUsed
                );

            case PowerPlantType.Oil:
                hybridCapacityUsed =
                    currentPlayer.hybridCapacity - this.discardedPowerPlant!.cost * 2 > 0
                        ? Math.max(0, currentPlayer.coalLeft - currentPlayer.coalCapacity)
                        : 0;
                return (
                    currentPlayer.oilCapacity +
                        currentPlayer.hybridCapacity -
                        this.discardedPowerPlant!.cost * 2 +
                        parseInt(this.resourcesToDiscard[0].value) <
                    currentPlayer.oilLeft + hybridCapacityUsed
                );

            case PowerPlantType.Garbage:
                return (
                    currentPlayer.garbageCapacity -
                        this.discardedPowerPlant!.cost * 2 -
                        currentPlayer.garbageLeft +
                        parseInt(this.resourcesToDiscard[0].value) <
                    0
                );

            case PowerPlantType.Uranium:
                return (
                    currentPlayer.uraniumCapacity -
                        this.discardedPowerPlant!.cost * 2 -
                        currentPlayer.uraniumLeft +
                        parseInt(this.resourcesToDiscard[0].value) <
                    0
                );

            case PowerPlantType.Hybrid:
                const coalDiscarded = parseInt(this.resourcesToDiscard[0].value);
                const oilDiscarded = parseInt(this.resourcesToDiscard[1].value);
                const newHybridCapacity = currentPlayer.hybridCapacity - this.discardedPowerPlant!.cost * 2;
                const coalInHybrid = Math.max(0, currentPlayer.coalLeft - currentPlayer.coalCapacity - coalDiscarded);
                const oilInHybrid = Math.max(0, currentPlayer.oilLeft - currentPlayer.oilCapacity - oilDiscarded);

                return newHybridCapacity < coalInHybrid + oilInHybrid;
        }

        return true;
    }

    powerPlantClick(powerPlant: PowerPlant) {
        if (this.G?.phase == Phase.Auction) {
            if (powerPlant.type == PowerPlantType.Wind || powerPlant.type == PowerPlantType.Nuclear) {
                this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
            } else {
                const currentPlayer = this.G!.players[this.player!];

                switch (powerPlant.type) {
                    case PowerPlantType.Coal:
                        if (
                            currentPlayer.powerPlants.filter((pp) => pp.type == powerPlant.type).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.Hybrid).length ==
                            1
                        ) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        if (currentPlayer.coalLeft == 0) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        this.resourcesToDiscard = [{ name: 'Coal', value: '0', max: currentPlayer.coalLeft }];
                        break;

                    case PowerPlantType.Oil:
                        if (
                            currentPlayer.powerPlants.filter((pp) => pp.type == powerPlant.type).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.Hybrid).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.GarbageOilHybrid)
                                    .length ==
                            1
                        ) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        if (currentPlayer.oilLeft == 0) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        this.resourcesToDiscard = [{ name: 'Oil', value: '0', max: currentPlayer.oilLeft }];
                        break;

                    case PowerPlantType.Garbage:
                        if (
                            currentPlayer.powerPlants.filter((pp) => pp.type == powerPlant.type).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.GarbageOilHybrid)
                                    .length ==
                            1
                        ) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        if (currentPlayer.garbageLeft == 0) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        this.resourcesToDiscard = [{ name: 'Garbage', value: '0', max: currentPlayer.garbageLeft }];

                        break;

                    case PowerPlantType.Uranium:
                        if (currentPlayer.powerPlants.filter((pp) => pp.type == powerPlant.type).length == 1) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        if (currentPlayer.uraniumLeft == 0) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        this.resourcesToDiscard = [{ name: 'Uranium', value: '0', max: currentPlayer.uraniumLeft }];
                        break;

                    case PowerPlantType.Hybrid:
                        if (
                            currentPlayer.powerPlants.filter((pp) => pp.type == powerPlant.type).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.Coal).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.Oil).length ==
                            1
                        ) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        if (currentPlayer.coalLeft + currentPlayer.oilLeft == 0) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        this.resourcesToDiscard = [
                            { name: 'Coal', value: '0', max: currentPlayer.coalLeft },
                            { name: 'Oil', value: '0', max: currentPlayer.oilLeft },
                        ];
                        break;

                    case PowerPlantType.GarbageOilHybrid:
                        if (
                            currentPlayer.powerPlants.filter((pp) => pp.type == powerPlant.type).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.Garbage).length +
                                currentPlayer.powerPlants.filter((pp) => pp.type == PowerPlantType.Oil).length ==
                            1
                        ) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        if (currentPlayer.garbageLeft + currentPlayer.oilLeft == 0) {
                            this.sendMove({ name: MoveName.DiscardPowerPlant, data: powerPlant.number });
                            return;
                        }

                        // Same order as the engine's move.extra: [garbage, oil].
                        this.resourcesToDiscard = [
                            { name: 'Garbage', value: '0', max: currentPlayer.garbageLeft },
                            { name: 'Oil', value: '0', max: currentPlayer.oilLeft },
                        ];
                        break;
                }

                this.discardedPowerPlant = powerPlant;
                this.discardVisible = true;
            }
        } else if (this.G?.phase == Phase.Bureaucracy) {
            let resourcesSpent: ResourceType[] = [];
            switch (powerPlant.type) {
                case PowerPlantType.Coal:
                    resourcesSpent = Array(powerPlant.cost).fill(ResourceType.Coal);
                    break;
                case PowerPlantType.Oil:
                    resourcesSpent = Array(powerPlant.cost).fill(ResourceType.Oil);
                    break;
                case PowerPlantType.Garbage:
                    resourcesSpent = Array(powerPlant.cost).fill(ResourceType.Garbage);
                    break;
                case PowerPlantType.Uranium:
                    resourcesSpent = Array(powerPlant.cost).fill(ResourceType.Uranium);
                    break;
                case PowerPlantType.Hybrid:
                case PowerPlantType.GarbageOilHybrid:
                    const currentPlayer = this.G!.players[this.player!];
                    resourcesSpent = currentPlayer.resourcesUsed;
                    resourcesSpent.sort();
                    currentPlayer.resourcesUsed = [];
                    currentPlayer.powerPlantsNotUsed = currentPlayer.powerPlantsNotUsed.filter(
                        (x) => x != powerPlant.number
                    );

                    break;
            }

            // Send the engine's own offer for a single-fuel plant: it can differ from the printed card
            // (SwitzerlandCustom's Alpine +1 and aged cheese). Hybrids carry the mix the player picked.
            const offered =
                powerPlant.type == PowerPlantType.Hybrid || powerPlant.type == PowerPlantType.GarbageOilHybrid
                    ? undefined
                    : this.G!.players[this.player!].availableMoves?.[MoveName.UsePowerPlant]?.find(
                          (m) => m.powerPlant == powerPlant.number
                      );
            this.sendMove({
                name: MoveName.UsePowerPlant,
                data: offered ?? {
                    powerPlant: powerPlant.number,
                    resourcesSpent,
                    citiesPowered: powerPlant.citiesPowered,
                },
            });

            this.disablePass = true;
            setTimeout(() => (this.disablePass = false), 1000);
        }
    }

    discardResource(resource) {
        this.sendMove({
            name: MoveName.DiscardResources,
            data: resource,
        });
    }

    sendMove(move, submit = true) {
        if (this.paused || this.interactionDisabled || this.analysisMoneyPending || this.analysisMoneyTarget !== null) {
            return;
        }

        if (this.tutorialMove) {
            this.tutorialMove(move);
            return;
        }

        if (this.roundPlan) {
            try {
                const entering = this.roundPlan.state.phase !== Phase.Bureaucracy;
                this.roundPlan = planMove(this.roundPlan, move);
                // Green plants start powered, as they do in the live game.
                if (entering) this.roundPlan = powerFreePlants(this.roundPlan);
                this.planningError = '';
                this.showPlan();
            } catch (error) {
                this.planningError = String(error instanceof Error ? error.message : error);
            }
            return;
        }

        // What the board offered when this click was judged — the same list the
        // button that produced it was enabled from.
        const offeredWhenClicked =
            this.player != undefined && this.G && this.G.players[this.player]
                ? this.G.players[this.player].availableMoves
                : undefined;
        const theServerOfferedThisMove = !!offeredWhenClicked && !!offeredWhenClicked[move.name];

        // Stamp the move ONCE, when it enters the turn buffer. This client stamp is the
        // move's identity for reconciling the buffer against the server's echo, and it
        // drives the clocks in the LOCAL preview below. The engine never reads the system
        // clock itself, so the stamp travels with the move on every resend of the buffer.
        // For the authoritative per-player clocks the server re-stamps a single server
        // clock (`serverTime`) in `wrapper.move`: browser clocks are skewed, and a stamp
        // shared across players is what keeps a fast clock from inflating its own timer.
        const stamped = { ...move, time: Date.now() };
        this.turnMoves.push(stamped);

        // Preview the move locally BEFORE sending it. Without this the board — and with
        // it `availableMoves` — stays frozen on the last server reply, so every click
        // made while a response is in flight is judged against a stale list. Buy one
        // resource past what your plants can hold and the platform rejects the whole
        // replayed buffer with "Wrong argument for the command BuyResource"; the
        // rejected move then stays in the buffer, so every later action resends it and
        // fails again until the page is refreshed (#131).
        let preview: GameState | null = null;

        if (this.committedState && this.player != undefined) {
            const buffered = this.turnMoves.length;
            preview = this.replayTurnBuffer();

            if (this.turnMoves.length < buffered) {
                // The replay could not carry the move — which is NOT the same thing as
                // the move being illegal, and telling them apart is the whole job here.
                //
                // The state a player holds is stripped of everything they may not see.
                // A fastBid auction keeps the other players' sealed bids hidden, so the
                // response that RESOLVES that auction cannot be replayed on this copy at
                // all: the engine reaches for a bid that was stripped out and throws.
                // A human is almost always the last to answer — bots reply instantly —
                // so treating that as a refusal silently swallowed nearly every Pass in
                // a fastBid auction, with an enabled button and no way to tell.
                //
                // So defer to the only authority on legality that this viewer has: the
                // `availableMoves` the server sent. If it offered the move, send it and
                // let the server replay it from the full state; just do not pretend to
                // preview what could not be previewed.
                const onlyThisMoveWasDropped = this.turnMoves.length === buffered - 1;

                if (engineRefusedIt(this.lastReplayFailure) || !theServerOfferedThisMove || !onlyThisMoveWasDropped) {
                    // A genuinely stale click (#131): the engine asserted against it on
                    // a state it could read in full. The board already shows the truth.
                    return;
                }

                this.turnMoves.push(stamped);
                preview = null;
            }
        }

        // Send the WHOLE turn so far: the platform is stateless between calls and
        // replays the buffer from the last committed (saved) state.
        if (submit) this.emitter.emit('move', [...this.turnMoves]);

        // Only adopt a preview that is still TENTATIVE. A committing move (Pass, a bid
        // that ends an auction) replays hidden outcomes — deck draws, upkeep — on a
        // state whose deck and seed are stripped, so its preview would flash bogus
        // results; wait for the server's committed answer instead. The echo of this
        // same buffer lands next and is authoritative, and it owns the sound, so the
        // preview stays silent rather than doubling it.
        if (preview && preview.newTurn === false) {
            this.replaceState(preview, false, false);
        }
    }

    gameEnded(G: GameState) {
        return ended(G);
    }

    /**
     * Is every player's cash public?
     *
     * Money is hidden information while a game is running, but a finished game has
     * nothing left to hide — the engine's `stripSecret` reveals it and the end-game
     * table prints it. The replay scrubber, though, shows a RECONSTRUCTED mid-game
     * state, and `ended()` on that state is false however long ago the game actually
     * finished. So stepping back through a finished game blacked out everyone
     * else's cash, which is most of what makes a replay worth reviewing: you could
     * not tell whether someone ending the game early would have changed the result
     * (eric-hu, #130). Ask whether the GAME is over, not whether the step being
     * displayed is.
     *
     * An in-progress game stays hidden, which is the point — the reconstruction
     * derives every player's true cash from the log, so this gate is the only thing
     * standing between a mid-game replay and other people's wallets.
     */
    get moneyIsPublic(): boolean {
        return !!this.G && (!!this.G.options.showMoney || this.gameIsOver || ended(this.G));
    }

    canMove() {
        return (
            !this.interactionDisabled &&
            !this.analysisMoneyPending &&
            this.analysisMoneyTarget === null &&
            this.player != undefined &&
            this.G &&
            this.G.currentPlayers.includes(this.player!) &&
            this.G.players[this.player!] &&
            this.G.players[this.player!].availableMoves
        );
    }

    canPass() {
        if (!this.canMove()) return false;

        if (this.disablePass || this.poweringSubmitting) return false;

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return !!availableMoves[MoveName.Pass];
    }

    canUndo() {
        if (this.roundPlan) return this.roundPlan.entries.length > 0;
        if (!this.canMove()) return false;

        if (this.poweringSubmitting) return false;
        // Free activations are restored by Undo; only fuel choices are undoable here.
        if (this.G?.phase === Phase.Bureaucracy && !this.tutorialMove && !this.preferences.analysis) {
            return this.turnMoves.some(
                (move) => move.name === MoveName.UsePowerPlant && move.data.resourcesSpent.length > 0
            );
        }
        return this.turnMoves.length > 0;
    }

    canBid() {
        if (this.changingBid) return this.revisionBids.length > 0;
        if (!this.canMove()) return false;

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return !!availableMoves[MoveName.Bid];
    }

    canChoose() {
        if (!this.canMove()) return false;

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return !!availableMoves[MoveName.ChoosePowerPlant];
    }

    buyableResources(): { resource: ResourceType; side?: 'north' | 'south'; fromStorage?: boolean }[] {
        if (!this.canMove()) return [];

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return availableMoves[MoveName.BuyResource] || [];
    }

    canBuyResource(resource?: ResourceType) {
        if (!this.canMove()) return false;

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        if (!resource) {
            return !!availableMoves[MoveName.BuyResource];
        } else {
            return (
                !!availableMoves[MoveName.BuyResource] &&
                availableMoves[MoveName.BuyResource]!.find((m) => m.resource == resource)
            );
        }
    }

    getChooseablePowerPlants() {
        if (!this.canMove()) return [];

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return availableMoves[MoveName.ChoosePowerPlant];
    }

    getBuildableCities() {
        if (!this.canMove()) return [];

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return (availableMoves[MoveName.Build] && availableMoves[MoveName.Build]!.map((c) => c.name)) || [];
    }

    /**
     * What each buildable city would cost this player, keyed by city name (#148).
     *
     * The total is not computed here: `available-moves` already sums the shortest-path
     * connection cost and the slot cost for the number of players ALREADY in the city
     * (10/15/20 in the standard build, per-map `slotCosts` otherwise), then drops every
     * city the player cannot afford. That per-city occupancy is exactly what #148 asks
     * about in Step 3, so the number only needed surfacing — the viewer was discarding
     * it and keeping the names.
     *
     * A map with a free jump (Japan) offers the same city twice at two prices, so both
     * are kept; a city reachable ONLY by jump has no `price`.
     */
    getBuildableCityPrices(): Record<string, { price?: number; jumpPrice?: number }> {
        if (!this.canMove()) return {};

        const moves = this.G!.players[this.player!].availableMoves![MoveName.Build];
        if (!moves) return {};

        const prices: Record<string, { price?: number; jumpPrice?: number }> = {};
        for (const move of moves) {
            if (!prices[move.name]) {
                prices[move.name] = {};
            }
            if (move.freeJump) {
                prices[move.name].jumpPrice = move.price;
            } else {
                prices[move.name].price = move.price;
            }
        }
        return prices;
    }

    getPickableRegions(): string[] {
        if (!this.canMove()) return [];

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return availableMoves[MoveName.ChooseRegion] || [];
    }

    pickRegion(region: string) {
        this.sendMove({ name: MoveName.ChooseRegion, data: region });
    }

    canChooseColor() {
        if (!this.canMove()) return false;

        const currentPlayer = this.G!.players[this.player!];
        return !!currentPlayer.availableMoves![MoveName.ChooseColor];
    }

    getChooseableColors(): string[] {
        if (!this.canMove()) return [];

        const currentPlayer = this.G!.players[this.player!];
        return currentPlayer.availableMoves![MoveName.ChooseColor] || [];
    }

    chooseColor(color: string) {
        this.sendMove({ name: MoveName.ChooseColor, data: color });
    }

    /** The other players' custom colours, shown in the colour draft so the picker can steer clear of them. */
    get customColorPlayers(): { id: number; name: string; color: string }[] {
        if (!this.G) return [];
        const custom = customPlayerColors(this.preferences, this.G.setupPlayerColors);
        return this.G.players
            .filter((player) => player.id !== this.player && custom[player.id])
            .map((player) => ({ id: player.id, name: player.name ?? '', color: custom[player.id]! }));
    }

    /** A colour offered in the draft that would be confused with another player's custom colour. */
    colorTooClose(color: string): boolean {
        return this.customColorPlayers.some((entry) => coloursClash(color, entry.color, this.defaultPlayerColors));
    }

    playerHasUsedFreeJump(playerIndex: number): boolean {
        const player = this.G?.players[playerIndex];
        if (!player) return false;
        if (player.usedFreeJump) return true;
        if (this.G?.log) {
            for (const entry of this.G.log) {
                if (entry.type === 'move' && (entry as any).player === playerIndex) {
                    const move = (entry as any).move;
                    if (move?.name === MoveName.Build && move?.data?.freeJump === true) {
                        return true;
                    }
                }
            }
        }
        return false;
    }

    canBuild(city: City) {
        if (!this.canMove()) return false;

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        return !!availableMoves[MoveName.Build] && availableMoves[MoveName.Build]!.find((c) => c.name == city.name);
    }

    canUsePowerPlant(powerPlant: PowerPlant) {
        if (!this.canMove()) return false;

        const currentPlayer = this.G!.players[this.player!];
        const availableMoves = currentPlayer.availableMoves!;

        if (currentPlayer.resourcesUsed.length > 0) {
            return false;
        } else if (this.G?.phase == Phase.Bureaucracy) {
            return (
                !!availableMoves[MoveName.UsePowerPlant] &&
                availableMoves[MoveName.UsePowerPlant]!.find((p) => p.powerPlant == powerPlant.number)
            );
        } else if (this.G?.phase == Phase.Auction) {
            return (
                !!availableMoves[MoveName.DiscardPowerPlant] &&
                availableMoves[MoveName.DiscardPowerPlant]!.find((p) => p == powerPlant.number)
            );
        }
    }

    // Whether the power plants the player has already used this Bureaucracy
    // phase can cover every city they own — if so, the unused plants are
    // surplus and passing without them is not worth a warning.
    canPowerAllCitiesWithUsedPlants(player: Player): boolean {
        const usedPlants = player.powerPlants.filter(
            (p) => !player.powerPlantsNotUsed.includes(p.number) && !awaitsPermit(player, p)
        );
        return usedPlants.reduce((sum, p) => sum + p.citiesPowered, 0) >= player.cities.length;
    }

    canPowerAllPlants(player: Player): boolean {
        // Calculate total resource requirements for all power plants
        let coalUsed = 0;
        let oilUsed = 0;
        let garbageUsed = 0;
        let uraniumUsed = 0;
        let hybridUsed = 0;
        let garbageOilUsed = 0;
        for (const powerPlant of player.powerPlants) {
            // Australia: uranium mines never power cities, so they need no fuel
            // (there isn't even a uranium row in the main market to buy it from).
            if (this.G && isUraniumMine(this.G, powerPlant)) {
                continue;
            }
            switch (powerPlant.type) {
                case PowerPlantType.Coal:
                    coalUsed += powerPlant.cost;
                    break;
                case PowerPlantType.Oil:
                    oilUsed += powerPlant.cost;
                    break;
                case PowerPlantType.Garbage:
                    garbageUsed += powerPlant.cost;
                    break;
                case PowerPlantType.Uranium:
                    uraniumUsed += powerPlant.cost;
                    break;
                case PowerPlantType.Hybrid:
                    hybridUsed += powerPlant.cost;
                    break;
                case PowerPlantType.GarbageOilHybrid:
                    garbageOilUsed += powerPlant.cost;
                    break;
            }
        }

        // Check if player has enough resources, accounting for hybrid plants which can use either coal or oil
        if (
            coalUsed > player.coalLeft ||
            oilUsed > player.oilLeft ||
            // SwitzerlandCustom: an aged cheese cube burns as two.
            garbageUsed > player.garbageLeft + Math.min(player.agedCheese ?? 0, player.garbageLeft) ||
            uraniumUsed > player.uraniumLeft
        ) {
            return false;
        }
        const remainingCoal = player.coalLeft - coalUsed;
        const remainingOil = player.oilLeft - oilUsed;
        if (hybridUsed > remainingCoal + remainingOil) {
            return false;
        }
        // Garbage/oil hybrids share the leftover oil with coal/oil hybrids.
        const remainingGarbage = player.garbageLeft - garbageUsed;
        if (
            garbageOilUsed > remainingGarbage + remainingOil ||
            hybridUsed + garbageOilUsed > remainingCoal + remainingOil + remainingGarbage
        ) {
            return false;
        }
        return true;
    }

    // Whether this player has bought at least one resource during their current
    // resource-buying turn — i.e. the consecutive run of their own moves at the tail
    // of the log includes a BuyResource. (In the Resources phase only the current
    // player acts, so their turn is exactly that tail run.)
    playerBoughtResourceThisTurn(): boolean {
        const log = this.G!.log;
        for (let i = log.length - 1; i >= 0; i--) {
            const entry = log[i];
            if (entry.type !== 'move' || entry.player !== this.player) return false;
            if (entry.move.name === MoveName.BuyResource) return true;
        }
        return false;
    }

    playerActivatedPlantThisTurn(): boolean {
        const player = this.player === undefined ? undefined : this.G?.players[this.player];
        // Powering can be simultaneous: use this player's activation state rather
        // than the log tail, which may include other players' actions.
        return !!player?.powerPlants.some(
            (plant) => !player.powerPlantsNotUsed.includes(plant.number) && !awaitsPermit(player, plant)
        );
    }

    // Check this building turn, not the player's total city count from older rounds.
    playerBuiltCityThisTurn(): boolean {
        const log = this.G!.log;
        for (let i = log.length - 1; i >= 0; i--) {
            const entry = log[i];
            if (entry.type !== 'move' || entry.player !== this.player) return false;
            if (entry.move.name === MoveName.Pass) return false;
            if (entry.move.name === MoveName.Build) return true;
        }
        return false;
    }

    toggleColorBlind() {
        this.preferences.colorBlind = !this.preferences.colorBlind;
        this.emitter.emit('update:preference', { name: 'colorBlind', value: this.preferences.colorBlind });
    }

    get holidaySeason(): boolean {
        return inHolidaySeason();
    }

    get holidaySetting(): HolidayDecorations {
        return this.preferences.holidayDecorations ?? 'on';
    }

    get holidayLabel(): string {
        const now = { on: 'On', calm: 'Calm (lights still)', off: 'Off' }[this.holidaySetting];
        return `Holiday decorations: ${now}`;
    }

    get othersWearSkins(): boolean {
        return othersWearSkins(this.preferences, this.G?.players.length ?? 0, this.player);
    }

    /** Your own skin, chosen from the board: a seated player whose seat the platform describes (pro, skins). */
    get canPickHouseLook(): boolean {
        const seat = this.player;
        return seat !== undefined && !!this.G?.players[seat] && !!this.preferences.bgs?.players?.[seat];
    }

    get houseLookChoices(): HouseLookChoice[] {
        return this.canPickHouseLook ? houseLookChoices(this.preferences, this.player!) : [];
    }

    get myHouseLookLabel(): string {
        const current = this.houseLookChoices.find((choice) => choice.current)?.effect ?? 'plain';
        return `Your house skin: ${HOUSE_EFFECT_NAMES[current]}. Tap to change it`;
    }

    houseLookChoiceLabel(choice: HouseLookChoice): string {
        const name = HOUSE_EFFECT_NAMES[choice.effect];
        if (choice.current) return `${name} (wearing it)`;
        return choice.allowed ? name : `${name}: for supporters`;
    }

    /** The row under the board options: your house first, then others' skins, then the Christmas snowflake. */
    get othersSkinsX(): number {
        return this.canPickHouseLook ? 85 : 15;
    }

    get holidayX(): number {
        return this.othersSkinsX + (this.othersWearSkins ? 35 : 0);
    }

    /**
     * Wear another skin. The platform saves it as this player's shared preference and sends it to everyone at the
     * table (a supporter skin comes back plain for a non-supporter, so the picker only offers what it will keep).
     * Shown here at once rather than after the round trip.
     */
    pickHouseLook(choice: HouseLookChoice) {
        if (!choice.allowed) return;
        this.housePickerOpen = false;
        if (choice.current) return;
        const seat = this.preferences.bgs!.players![this.player!];
        this.$set(seat, 'sharedPreferences', { ...(seat.sharedPreferences ?? {}), houseEffect: choice.effect });
        this.emitter.emit('update:preference', { name: 'houseEffect', value: choice.effect });
    }

    get othersSkinsSetting(): OthersHouseEffects {
        return this.preferences.othersHouseEffects ?? 'on';
    }

    get othersSkinsLabel(): string {
        const now = { on: 'On', calm: 'Calm (still)', off: 'Off' }[this.othersSkinsSetting];
        return `Other players' house skins: ${now}`;
    }

    cycleOthersHouseEffects() {
        const value = nextOthersHouseEffects(this.preferences.othersHouseEffects);
        this.$set(this.preferences, 'othersHouseEffects', value);
        this.emitter.emit('update:preference', { name: 'othersHouseEffects', value });
    }

    cycleHolidayDecorations() {
        const value = nextHolidaySetting(this.preferences.holidayDecorations);
        this.$set(this.preferences, 'holidayDecorations', value);
        this.emitter.emit('update:preference', { name: 'holidayDecorations', value });
    }

    toggleTextActions() {
        const value = !this.preferences.textActions;
        this.$set(this.preferences, 'textActions', value);
        this.emitter.emit('update:preference', { name: 'textActions', value });
    }

    toggleUnselectedRegions() {
        const value = this.preferences.showUnselectedRegions === false;
        this.$set(this.preferences, 'showUnselectedRegions', value);
        this.emitter.emit('update:preference', { name: 'showUnselectedRegions', value });
    }

    get unselectedNetwork() {
        return inactiveMapNetwork(this.G?.map, this.G?.options.variant);
    }

    get hasUnselectedRegions(): boolean {
        return this.unselectedNetwork.cities.length > 0;
    }

    getStatusMessage() {
        if (this.roundPlan)
            return this.roundPlan.finished
                ? 'Simulation complete · Round ' + this.roundPlan.state.round
                : 'Planning · ' +
                      (this.roundPlan.state.phase === Phase.Bureaucracy
                          ? 'Powering cities'
                          : this.roundPlan.state.phase);
        // Color draft (chooseColors): prompt the current picker, even on the very
        // first turn before any moves are in the log.
        if (
            this.G &&
            this.G.phase == Phase.ColorSelection &&
            this.player !== undefined &&
            this.G.currentPlayers.includes(this.player)
        ) {
            return 'Choose your color.';
        }

        // Region draft (chooseRegions): show the pick prompt to the current picker
        // even on the very first turn, before any moves are in the log.
        if (
            this.G &&
            this.G.phase == Phase.RegionSelection &&
            this.player !== undefined &&
            this.G.currentPlayers.includes(this.player)
        ) {
            const draft = this.G.regionDraft;
            return draft
                ? `Choose a region to play in (${draft.picked.length + 1} of ${draft.regionsNeeded}).`
                : 'Choose a region to play in.';
        }

        if (!this.G || this.G.log.length == 1) {
            return 'Game Start!';
        } else if (this.G.currentPlayers.length === 0) {
            return 'Game ended!';
        } else if (this.player !== undefined && this.G?.currentPlayers.includes(this.player)) {
            const currentPlayer = this.G.players[this.player];
            if (currentPlayer.availableMoves![MoveName.ChoosePowerPlant]) {
                if (currentPlayer.availableMoves![MoveName.Pass]) {
                    return 'Choose a Power Plant to start an auction, or pass.';
                }

                return 'Choose a Power Plant to start an auction.';
            } else if (currentPlayer.availableMoves![MoveName.Bid]) {
                return "It's your turn to bid!";
            } else if (currentPlayer.availableMoves![MoveName.BuyResource]) {
                return 'Buy resources on the market, or pass.';
            } else if (currentPlayer.availableMoves![MoveName.Build]) {
                return 'Build a new city, or pass.';
            } else if (currentPlayer.availableMoves![MoveName.UsePowerPlant]) {
                if (currentPlayer.resourcesUsed.length != 0) {
                    return 'Choose which resources to spend.';
                }

                return 'Choose which Power Plant to use.';
            } else if (currentPlayer.availableMoves![MoveName.DiscardPowerPlant]) {
                return 'Choose which Power Plant to discard.';
            } else if (currentPlayer.availableMoves![MoveName.DiscardResources]) {
                return 'Choose which resources to discard.';
            }

            return "It's your turn!";
        } else {
            let log = this.G.log[this.G.log.length - 1];
            if (log.type == 'move') {
                return log.simple;
            } else if (log.type == 'event') {
                return log.event;
            }
        }
    }

    isCurrentPlayer(player) {
        return this.G && this.G.currentPlayers.includes(player);
    }

    get logReversed() {
        let logReversed: string[] = [];
        if (this.G && this.G.log) {
            this.G.log.forEach((log) => {
                if (log.type == 'event') {
                    logReversed.push(log.pretty || log.event);
                } else if (log.type == 'move') {
                    logReversed.push(log.pretty);
                }
            });

            logReversed.reverse();
        }

        return logReversed;
    }

    get logReversedSimple() {
        let logReversed: string[] = [];
        if (this.G && this.G.log) {
            this.G.log.forEach((log) => {
                if (log.type == 'event') {
                    logReversed.push(log.event);
                } else if (log.type == 'move') {
                    logReversed.push(log.simple);
                }
            });

            logReversed.reverse();
        }

        return logReversed;
    }

    @Watch('G.log')
    onLogChanged() {
        this.emitter.emit('replaceLog', [...this.logReversedSimple].reverse());
    }

    get sortedPlayers() {
        return playersSortedByScore(this.G!);
    }

    // Standard competition ranking: players level on cities powered, money and cities
    // share a place rather than being split by table order.
    finalRanking(player: Player): { ranking: number; tied: boolean } {
        const key = (p: Player) => [p.citiesPowered, p.money, p.cities.length];
        const mine = key(player);
        let ranking = 1;
        let tied = false;
        for (const other of this.G!.players) {
            if (other.id == player.id) continue;
            const theirs = key(other);
            const cmp = theirs.map((v, i) => v - mine[i]).find((d) => d != 0) ?? 0;
            if (cmp > 0) ranking++;
            else if (cmp == 0) tied = true;
        }
        return { ranking, tied };
    }

    placeLabel(player: Player): string {
        const { ranking, tied } = this.finalRanking(player);
        const ordinal = ranking + (['st', 'nd', 'rd'][ranking - 1] ?? 'th');
        return tied ? `Tied ${ordinal}` : ordinal;
    }

    // Plants bought and the turn order are not kept in the state, so they take a replay:
    // only when the table is opened.
    @Watch('spendingVisible')
    onSpendingVisible(visible: boolean) {
        if (!visible || !this.G || this.gameReplayStats?.logLength === this.G.log.length) return;
        this.gameReplayStats = { logLength: this.G.log.length, stats: replayStats(this.G) };
    }

    // Rows of the end-of-game Spending table, in display order.
    get spendingRows(): { label: string; value: (player: Player) => string | number }[] {
        return [
            { label: 'Income', value: (p) => p.totalIncome },
            // Each player's share of all the income paid out over the game.
            { label: 'Revenue Share', value: (p) => revenueShare(this.G!, p) },
            { label: 'Spending: Cities', value: (p) => p.totalSpentCities },
            { label: 'Spending: Connections', value: (p) => p.totalSpentConnections },
            {
                // What each city on the board effectively cost: the house price plus
                // the connection cost paid to reach it, averaged over cities built.
                label: 'Cost per City',
                value: (p) =>
                    p.cities.length
                        ? ((p.totalSpentCities + p.totalSpentConnections) / p.cities.length).toFixed(1)
                        : '-',
            },
            { label: 'Spending: Plants', value: (p) => p.totalSpentPlants },
            { label: 'Plants Bought', value: (p) => this.gameReplayStats?.stats?.plantsBought[p.id] ?? '-' },
            { label: 'Spending: Resources', value: (p) => p.totalSpentResources },
            // Income over the game for each dollar spent on plants and fuel.
            { label: 'Return on Plant Spend', value: (p) => returnOnPlantSpend(p) },
            {
                // 1 is the leader's seat, up to the number of players.
                label: 'Average Turn Order',
                value: (p) => this.gameReplayStats?.stats?.averageTurnOrder[p.id].toFixed(1) ?? '-',
            },
            // Every clock is stopped once the game ends, so the banked total is final.
            { label: 'Time Used', value: (p) => formatDuration(playerTimeUsed(p)) },
        ];
    }

    // The map's rules as the map now defines them: a game keeps the text it was created
    // with in its state, so rules written later still reach games already under way.
    get mapSpecificRules(): string {
        if (!this.G) return '';
        const current = (this.G.options.variant == 'recharged' ? mapsRecharged : maps).find(
            (map) => map.name == this.G!.map.name
        );
        return current?.mapSpecificRules ?? this.G.map.mapSpecificRules ?? '';
    }

    // Games created since the engine followed this rule; Middle East and China have their own.
    get earlyStep3StartsStep2(): boolean {
        return !!this.G?.options.step2BeforeStep3 && this.G.map.name !== 'Middle East' && this.G.map.name !== 'China';
    }

    // The deck build for the deck and variant in play: the standard build, then this
    // map's departure from it (see deckBuildText).
    get deckBuild(): DeckBuildText {
        if (!this.G) return { standard: [], map: [] };
        return deckBuildText(this.G.map.name, this.G.options, this.G.players.length);
    }

    /** The board's turn: a map may set its own for the stacked (tall-screen) layout. */
    get mapRotation(): number {
        if (!this.G?.map) return 0;
        const portrait = this.G.map.mapRotationPortrait;
        return this.stacked && portrait !== undefined ? portrait : this.G.map.mapRotation || 0;
    }

    get mapTransform() {
        if (!this.G?.map) return '';
        const [mx, my] = this.G.map.mapPosition!;
        const rotation = this.mapRotation;
        if (!rotation) return `translate(${mx}, ${my})`;
        if (this.G.map.mapRotationCenter) {
            const [rx, ry] = this.G.map.mapRotationCenter;
            return `translate(${mx}, ${my}) rotate(${rotation}, ${rx}, ${ry})`;
        }
        const cities = this.G.map.cities;
        const xs = cities.map((c) => c.x);
        const ys = cities.map((c) => c.y);
        const cx = (Math.min(...xs) + Math.max(...xs)) / 2;
        const cy = (Math.min(...ys) + Math.max(...ys)) / 2;
        return `translate(${mx}, ${my}) rotate(${rotation}, ${cx}, ${cy})`;
    }

    // ── Portrait ("stacked") layout ─────────────────────────────────────────
    // The whole game is ONE svg laid out in per-map absolute coordinates: board
    // on the left, market and player boards in a right-hand column, resource
    // supply along the bottom. That composition assumes a landscape viewport.
    // On a portrait phone it letterboxes: measured at 390x844 the board drew at
    // 390x229 and left 73% of the screen empty, with 7x10px city slots and
    // 21x7px buttons.
    //
    // Rather than author a second set of coordinates for 24 maps, we re-use the
    // ones we already have: each group is measured with getBBox() and mapped
    // onto a full-width row by a single transform on its wrapper <g>. Nothing
    // inside the components changes. Desktop uses the same measurements to keep
    // the network clear of the track, markets and player boards.

    /** True while the portrait row layout is in effect. */
    stacked = false;
    readonly phasesForLayout = Object.values(Phase);
    private desktopLayoutKey = '';
    geographyBounds: MapBounds | null = null;
    geographyReady = false;
    /** Whether the viewport needs the compact portrait controls. */
    portraitViewport = false;
    geographyClipId = `powergrid-board-geography-${nextGeographyClipId++}`;

    /** Viewport the board was last laid out against, as `WxH` — see onViewportResize. */
    private lastViewport = '';
    private viewportObserver: ResizeObserver | null = null;
    /** Height of the stacked canvas, in scene units. */
    stackHeight = STACK_WIDTH;
    desktopHeight: number | null = null;
    /** Wrapper transform per slot; empty means "render as authored". */
    slotTransforms: Record<string, string> = {};

    get boardSurface() {
        // Geography extends behind the controls, clipped by the existing scene.
        return (this.preferences.geographicBackground || 'terrain') === 'terrain' && this.geographyReady
            ? '#96bcc5'
            : 'yellowgreen';
    }

    get sceneViewBox() {
        if (this.stacked) {
            return `0 0 ${STACK_WIDTH} ${this.stackHeight}`;
        }
        if (this.desktopHeight !== null) return `0 0 ${STACK_WIDTH} ${this.desktopHeight}`;
        return this.G?.map?.viewBox ? `0 0 ${this.G.map.viewBox[0]} ${this.G.map.viewBox[1]}` : '0 0 1500 800';
    }

    slotT(name: string): string | undefined {
        return this.slotTransforms[name];
    }

    /**
     * Only portrait viewports are re-laid out. A landscape phone already reads
     * well (the scene's own aspect ratio is close to the screen's), so leaving
     * it alone keeps the change surface small.
     */
    private isPortraitViewport(): boolean {
        return window.innerWidth < 900 && window.innerHeight > window.innerWidth * 1.1;
    }

    /**
     * The platform mounts the viewer in an iframe that is `display: none` until the
     * game state arrives, so the first measurement here is 0x0 — which is not a
     * landscape phone, it is nothing at all. Answering then would settle the layout
     * against a viewport that does not exist yet.
     */
    private viewportIsMeasurable(): boolean {
        return window.innerWidth > 0 && window.innerHeight > 0;
    }

    private shouldStack(): boolean {
        // Foldable phones keep the phone layout at every size, folded or open (see util/foldable).
        return isFoldablePhone() || this.isPortraitViewport();
    }

    relayout() {
        if (!this.viewportIsMeasurable()) {
            // Still hidden. Whoever reveals us triggers the observer below.
            return;
        }

        // Turns change labels, bids, highlights and animated piece bounds. Those
        // are not changes to the board's geometry: keep the layout until the
        // viewport, selected network, player count or language actually changes.
        const desktopKey = JSON.stringify({
            viewport: [window.innerWidth, window.innerHeight, this.$el.clientWidth],
            map: this.G?.map,
            players: this.G?.players.length,
            locale: this.preferences.locale,
            auctionSettings: this.reserveAutoPass,
        });
        if (!this.shouldStack() && !this.stacked && desktopKey === this.desktopLayoutKey) return;

        // Measure only playable cities and connections. Background geography and
        // faded regions cannot enlarge either layout.
        const network = this.map?.$el as SVGGraphicsElement | undefined;
        if (network && typeof network.getBBox === 'function') {
            const b = network.getBBox();
            // Decorative padding only; never included in the layout boxes below.
            const next = { x: b.x - 24, y: b.y - 24, width: b.width + 48, height: b.height + 48 };
            if (JSON.stringify(next) !== JSON.stringify(this.geographyBounds)) this.geographyBounds = next;
        }

        this.portraitViewport = this.isPortraitViewport();

        // getBBox() reports a group's box in its OWN user space, i.e. before its
        // own transform is applied — so measuring is safe even while a previous
        // stacked transform is in place, and a re-layout never feeds on its own
        // output.
        const boxes: Record<string, BoardBox> = {};
        for (const name of STACK_ROWS.flat()) {
            const el = this.$refs[slotRef(name)] as SVGGraphicsElement | undefined;
            if (!el || typeof el.getBBox !== 'function') continue;
            try {
                const bb = measureBoardBox(
                    el,
                    !this.shouldStack()
                        ? name === 'cityCount'
                            ? '.city-income-legend'
                            : name === 'resources'
                            ? '.resupply-strip'
                            : undefined
                        : undefined
                );
                if (bb.width > 0 && bb.height > 0) {
                    boxes[name] = bb;
                }
            } catch {
                // Not rendered yet (or detached) — skip; the next relayout catches it.
            }
        }

        if (!this.shouldStack()) {
            if (this.stacked) {
                // Let the desktop resource track and vertical mine market mount
                // before measuring them; the stacked watcher schedules that pass.
                this.stacked = false;
                this.slotTransforms = {};
                return;
            }
            if (!boxes.map || !boxes.resources) return;
            const scene = this.$el.querySelector('#scene') as SVGSVGElement;
            const width = this.$el.clientWidth || window.innerWidth;
            const top = scene.getBoundingClientRect().top + window.scrollY;
            const availableHeight = Math.max(240, window.innerHeight - top - 8);
            const layout = desktopBoardLayout(boxes, STACK_WIDTH, (STACK_WIDTH * availableHeight) / width, {
                pixelsPerUnit: width / STACK_WIDTH,
                // Circular city markers have a 25-unit radius. Bremen's larger
                // district tiles do not need this compact-controls adjustment.
                cityDiameter: this.G?.map.cities.some((city) => city.connectionCost == null) ? 50 : 0,
            });
            this.desktopHeight = layout.height;
            this.slotTransforms = Object.fromEntries(
                Object.entries(layout.placements).map(([name, slot]) => [name, slot.transform])
            );
            this.desktopLayoutKey = desktopKey;
            return;
        }

        this.desktopLayoutKey = '';

        // A row of `h` scene units renders at h * (innerWidth / STACK_WIDTH) css px,
        // because the canvas width always maps to the viewport width.
        const unitsPerScreen = (STACK_MAX_ROW_SCREENS * window.innerHeight * STACK_WIDTH) / window.innerWidth;
        const heightCapFor = (height: number) => unitsPerScreen / height;

        const transforms: Record<string, string> = {};
        let y = STACK_PAD;
        for (const row of STACK_ROWS) {
            const present = row.filter((name) => boxes[name]);
            if (!present.length) continue;

            const gaps = STACK_GAP * (present.length - 1);
            const usable = STACK_WIDTH - 2 * STACK_PAD - gaps;
            const combined = present.reduce((sum, name) => sum + boxes[name].width, 0);
            // A slot may decline part of the row's scale so a neighbour keeps the
            // space, and no slot may grow past the height budget for one row.
            const ceilingOf = (name: string) =>
                Math.min(
                    STACK_SLOT_MAX_SCALE[name] ?? Infinity,
                    ((STACK_SLOT_MAX_WIDTH[name] ?? Infinity) * usable) / boxes[name].width,
                    heightCapFor(boxes[name].height),
                    STACK_MAX_SCALE
                );
            // What a capped slot declines is width left on the table: without this it
            // became margin either side of the row. Hand it to the slots that can
            // still grow — the round readout gives up ~130 units beside the buttons,
            // and the buttons are the part a thumb needs. Repeat until it settles:
            // growing the free slots can push one of them into its own ceiling, and
            // then there is more to re-split. rowScale only ever rises here, and a
            // slot that caps mid-loop leaves the row shorter than solved for, so the
            // row can never end up wider than the space it was given.
            // One scale per row keeps neighbours visually consistent. The cap stops a
            // small strip (the turn-order token row) from being blown up absurdly.
            let rowScale = Math.min(usable / combined, STACK_MAX_SCALE);
            for (let pass = 0; pass < present.length; pass++) {
                let cappedWidth = 0;
                let freeWidth = 0;
                for (const name of present) {
                    const ceiling = ceilingOf(name);
                    if (ceiling < rowScale) cappedWidth += boxes[name].width * ceiling;
                    else freeWidth += boxes[name].width;
                }
                if (!freeWidth) break;
                const grown = Math.min((usable - cappedWidth) / freeWidth, STACK_MAX_SCALE);
                if (grown <= rowScale + 0.0001) break;
                rowScale = grown;
            }
            const scaleOf = (name: string) => Math.min(rowScale, ceilingOf(name));
            const rowWidth = present.reduce((sum, name) => sum + boxes[name].width * scaleOf(name), 0);
            const rowHeight = Math.max(...present.map((name) => boxes[name].height * scaleOf(name)));

            let x = (STACK_WIDTH - (rowWidth + gaps)) / 2;
            for (const name of present) {
                const bb = boxes[name];
                const scale = scaleOf(name);
                // Centre a shorter slot against the tallest one in its row.
                const top = y + (rowHeight - bb.height * scale) / 2;
                transforms[name] = `translate(${round(x - bb.x * scale)}, ${round(top - bb.y * scale)}) scale(${round(
                    scale,
                    4
                )})`;
                x += bb.width * scale + STACK_GAP;
            }
            y += rowHeight + STACK_GAP;
            // A strip of its own under the map for the zoom buttons, so they never cover a city.
            if (row.includes('map')) y += (MAP_ZOOM_STRIP_PX * STACK_WIDTH) / window.innerWidth;
        }

        this.stackHeight = Math.round(y + STACK_PAD - STACK_GAP);
        this.desktopHeight = null;
        this.slotTransforms = transforms;
        this.stacked = true;
    }

    /**
     * Entering or leaving the stacked layout swaps the printed resource track for the
     * box market, which is a different shape entirely. `relayout` sets `stacked` last,
     * so the swap only reaches the DOM a tick later — by which point the row heights
     * it just solved for describe the component that is no longer there. Measure again
     * once the swap has landed. This settles after one extra pass: the second run
     * leaves `stacked` unchanged, so it does not re-trigger.
     */
    @Watch('stacked')
    onStackedChanged() {
        this.scheduleRelayout();
    }

    private scheduleRelayout() {
        this.$nextTick(() => {
            this.relayout();
            // The map's box moves with the layout; let the new transforms render first.
            this.$nextTick(() => this.updateMapZoomRect());
        });
    }

    // ── Map zoom ────────────────────────────────────────────────────────────
    // A second, player-controlled zoom on the map alone, on top of the fitted
    // layout. Buttons, ctrl/trackpad pinch or (on desktop) the wheel, two-finger
    // pinch on touch screens, and dragging to pan once zoomed. The maths lives in
    // util/map-zoom.ts; here we only translate events into scene units.

    mapZoom: MapZoom = { ...MAP_ZOOM_IDENTITY };
    /** The map's laid-out box in scene units, or null until measured. */
    mapZoomRect: Rect | null = null;
    /** CSS pixels per scene unit, so the controls can be sized in pixels. */
    mapZoomPx = 0;
    /** Top-left of the zoom button row in scene units; see placeMapZoomControls. */
    mapZoomControlsAt: { x: number; y: number } | null = null;
    readonly MAP_ZOOM_BUTTON_PX = 26;
    mapClipId = `powergrid-map-zoom-${nextGeographyClipId++}`;
    mapSlotId = `powergrid-map-slot-${nextGeographyClipId++}`;
    private mapDrag: { id: number; lastX: number; lastY: number; startX: number; startY: number; moved: boolean } | null =
        null;
    private mapTouch: {
        mode: 'pan' | 'pinch';
        startX: number;
        startY: number;
        lastX: number;
        lastY: number;
        dist: number;
        moved: boolean;
    } | null = null;
    private suppressMapClick = false;

    /**
     * The map's house-price key (HawaiiCustom), placed where the viewer wants it. A saved game
     * keeps the engine's position inside G.map, so a later move has to be made here to reach
     * games already running. Hawaii's key used to sit in the top-right corner, right under the
     * zoom buttons: those are sized in screen pixels, so on a phone they covered its prices.
     * It now sits in the bottom-left sea, which no choice of regions puts under the buttons.
     */
    get houseLegend() {
        const map = this.G?.map;
        const legend = map?.houseLegend;
        const position = legend && HOUSE_LEGEND_POSITION[map!.name];
        return position ? { ...legend, position } : legend;
    }

    get mapZoomed() {
        return isZoomed(this.mapZoom);
    }

    get mapZoomT() {
        return zoomTransform(this.mapZoom);
    }

    get mapZoomControls() {
        return [
            {
                name: 'in',
                symbol: '+',
                label: `Zoom in on the map (or ${this.zoomModifier} + scroll, or pinch)`,
                enabled: this.mapZoom.k < MAP_ZOOM_MAX - 1e-6,
                action: () => this.zoomMapBy(MAP_ZOOM_STEP),
            },
            {
                name: 'out',
                symbol: '−',
                label: `Zoom out (or ${this.zoomModifier} + scroll)`,
                enabled: this.mapZoomed,
                action: () => this.zoomMapBy(1 / MAP_ZOOM_STEP),
            },
            {
                name: 'reset',
                symbol: '⟲',
                label: 'Fit the whole map',
                enabled: this.mapZoomed,
                action: () => (this.mapZoom = { ...MAP_ZOOM_IDENTITY }),
            },
        ];
    }

    // A method, not a getter: a getter becomes a cached computed, and $el is not reactive.
    private sceneEl(): SVGSVGElement | null {
        return (this.$el?.querySelector?.('#scene') as SVGSVGElement | null) ?? null;
    }

    /** Measure the map's box in scene units (the fitted layout, without the player's zoom). */
    updateMapZoomRect() {
        const scene = this.sceneEl();
        const slot = this.$refs.slotMap as SVGGraphicsElement | undefined;
        const layer = this.$refs.mapZoomLayer as SVGGraphicsElement | undefined;
        if (!scene || !slot || !layer || typeof slot.getBBox !== 'function') return;
        try {
            const bb = slot.getBBox();
            const layerCtm = layer.getScreenCTM();
            const slotCtm = slot.getScreenCTM();
            if (!layerCtm || !slotCtm || bb.width <= 0 || bb.height <= 0) return;
            // The zoom layer's CTM includes the zoom; dividing it out leaves the slot's
            // own (fitted) transform, in the scene's units.
            const m = layerCtm.inverse().multiply(slotCtm);
            const corners = [
                [bb.x, bb.y],
                [bb.x + bb.width, bb.y],
                [bb.x, bb.y + bb.height],
                [bb.x + bb.width, bb.y + bb.height],
            ].map(([x, y]) => [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]);
            const xs = corners.map((c) => c[0]);
            const ys = corners.map((c) => c[1]);
            const rect = {
                x: Math.min(...xs),
                y: Math.min(...ys),
                width: Math.max(...xs) - Math.min(...xs),
                height: Math.max(...ys) - Math.min(...ys),
            };
            const round = (r: Rect) => JSON.stringify(Object.values(r).map((n) => Math.round(n * 10) / 10));
            if (!this.mapZoomRect || round(rect) !== round(this.mapZoomRect)) this.mapZoomRect = rect;
            const viewWidth = Number(this.sceneViewBox.split(' ')[2]) || 1;
            this.mapZoomPx = scene.getBoundingClientRect().width / viewWidth;
            this.placeMapZoomControls();
            // A new layout may shrink the box; keep an existing zoom inside it.
            this.mapZoom = clampZoom(this.mapZoom, this.mapZoomRect);
        } catch {
            // Not rendered yet — the next relayout measures again.
        }
    }

    /** An element's on-screen box, in scene units; null while it is not rendered. */
    private sceneRectOf(el: Element | undefined): Rect | null {
        const box = el?.getBoundingClientRect?.();
        if (!box || box.width <= 0 || box.height <= 0) return null;
        const a = this.toScene(box.left, box.top);
        const b = this.toScene(box.right, box.bottom);
        if (!a || !b) return null;
        return { x: a[0], y: a[1], width: b[0] - a[0], height: b[1] - a[1] };
    }

    /**
     * Place the zoom button row (top-left, in scene units). Stacked (portrait): in the strip
     * the layout reserves under the map, right-aligned with it. Desktop: the first spot under
     * the power plant market that covers no city and no other board piece -- its right end
     * first, since the map packs to the market's left and on short screens climbs up beside
     * it (Korea, Paris, India at 1366x768), then its left end (Europe's two future rows put
     * the turn order under the right end). The map's top-right corner is the last resort.
     */
    private placeMapZoomControls() {
        const px = this.mapZoomPx;
        const r = this.mapZoomRect;
        if (!r || !(px > 0)) {
            this.mapZoomControlsAt = null;
            return;
        }
        const w = (3 * this.MAP_ZOOM_BUTTON_PX + 8) / px;
        const h = this.MAP_ZOOM_BUTTON_PX / px;
        if (this.stacked) {
            this.mapZoomControlsAt = { x: r.x + r.width - w - 4 / px, y: r.y + r.height + 4 / px };
            return;
        }
        const corner = { x: r.x + r.width - w - 8 / px, y: r.y + 8 / px };
        const m = this.sceneRectOf(this.$refs.slotPowerPlantMarket as Element | undefined);
        // A small gap under the market: on short screens the turn order sits only ~35px below it.
        const below = m ? m.y + m.height + 4 / px : 0;
        const candidates = m
            ? [
                  { x: m.x + m.width - w, y: below },
                  { x: m.x, y: below },
              ]
            : [];
        const blockers = STACK_ROWS.flat()
            .filter((name) => name !== 'map')
            .map((name) => this.sceneRectOf(this.$refs[slotRef(name)] as Element | undefined))
            .filter((b): b is Rect => !!b);
        const cities = this.citiesInScene();
        // Edges may touch; only a real overlap blocks a spot.
        const overlaps = (at: { x: number; y: number }, b: Rect) =>
            b.x < at.x + w && at.x < b.x + b.width && b.y < at.y + h && at.y < b.y + b.height;
        const free = (at: { x: number; y: number }) =>
            !blockers.some((b) => overlaps(at, b)) &&
            !cities.some((c) => {
                const dx = Math.max(at.x - c.x, 0, c.x - (at.x + w));
                const dy = Math.max(at.y - c.y, 0, c.y - (at.y + h));
                return dx * dx + dy * dy < c.r * c.r;
            });
        this.mapZoomControlsAt = candidates.find(free) ?? corner;
    }

    /** Each city's centre and marker radius in scene units, without the player's zoom. */
    private citiesInScene(): { x: number; y: number; r: number }[] {
        const layer = this.$refs.mapZoomLayer as SVGGraphicsElement | undefined;
        const mapEl = (this.map?.$el ?? null) as SVGGraphicsElement | null;
        const layerCtm = layer?.getScreenCTM?.();
        const mapCtm = mapEl?.getScreenCTM?.();
        if (!layerCtm || !mapCtm || !this.G) return [];
        // As in updateMapZoomRect: dividing out the zoom layer leaves the fitted transform.
        const t = layerCtm.inverse().multiply(mapCtm);
        const r = 27 * Math.hypot(t.a, t.b);
        return this.G.map.cities.map((c) => ({ x: t.a * c.x + t.c * c.y + t.e, y: t.b * c.x + t.d * c.y + t.f, r }));
    }

    private zoomMapBy(factor: number) {
        if (!this.mapZoomRect) this.updateMapZoomRect();
        if (!this.mapZoomRect) return;
        this.mapZoom = zoomCentre(this.mapZoom, factor, this.mapZoomRect);
    }

    /** Client (CSS px) coordinates → scene units. */
    private toScene(clientX: number, clientY: number): [number, number] | null {
        const ctm = this.sceneEl()?.getScreenCTM();
        if (!ctm) return null;
        const inv = ctm.inverse();
        return [inv.a * clientX + inv.c * clientY + inv.e, inv.b * clientX + inv.d * clientY + inv.f];
    }

    private inMapRect(p: [number, number] | null): p is [number, number] {
        const r = this.mapZoomRect;
        return !!p && !!r && p[0] >= r.x && p[0] <= r.x + r.width && p[1] >= r.y && p[1] <= r.y + r.height;
    }

    /** Ctrl on Windows and Linux, ⌘ on a Mac — the modifier that makes the wheel zoom. */
    get zoomModifier() {
        return typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘' : 'Ctrl';
    }

    /** Shown briefly when someone scrolls over the map without the modifier. */
    mapWheelHint = false;
    private mapWheelHintTimer: ReturnType<typeof setTimeout> | null = null;

    /** Where the hint's top-left corner goes, in scene units. */
    wheelHintAt: { x: number; y: number } | null = null;
    /** The hint's width in CSS pixels, fitted to its text once rendered. */
    wheelHintWidth = 160;

    private showMapWheelHint() {
        if (!this.mapWheelHint) this.placeMapWheelHint();
        this.mapWheelHint = true;
        if (this.mapWheelHintTimer) clearTimeout(this.mapWheelHintTimer);
        this.mapWheelHintTimer = setTimeout(() => (this.mapWheelHint = false), 1000);
    }

    /** Just under the house-count track (and its income legend); the map's own corner if it is missing. */
    private placeMapWheelHint() {
        const r = this.mapZoomRect;
        if (!r || !(this.mapZoomPx > 0)) return;
        const gap = 6 / this.mapZoomPx;
        let at = { x: r.x + gap, y: r.y + gap };
        const track = this.$refs.slotCityCount as SVGGraphicsElement | undefined;
        const box = track?.getBoundingClientRect?.();
        if (box && box.width > 0 && box.height > 0) {
            const p = this.toScene(box.left, box.bottom);
            if (p) at = { x: p[0], y: p[1] + gap };
        }
        this.wheelHintAt = at;
        this.$nextTick(() => {
            const text = this.$refs.wheelHintText as SVGTextContentElement | undefined;
            const length = text?.getComputedTextLength?.();
            if (length && length > 0) this.wheelHintWidth = Math.ceil(length) + 22;
        });
    }

    onSceneWheel(event: WheelEvent) {
        // A plain wheel always scrolls the page, as people expect: someone scrolling
        // down to the chat must never zoom by accident. Zooming takes Ctrl (⌘ on a
        // Mac) with the wheel; a trackpad pinch arrives as ctrl+wheel by itself.
        if (!this.mapZoomRect) this.updateMapZoomRect();
        const p = this.toScene(event.clientX, event.clientY);
        if (!this.mapZoomRect || !this.inMapRect(p)) return;
        if (!event.ctrlKey && !event.metaKey) {
            if (event.deltaY !== 0) this.showMapWheelHint();
            return;
        }
        // A mouse notch is ~100; a pinch sends many small deltas.
        const rate = Math.abs(event.deltaY) < 30 ? 0.01 : 0.002;
        const factor = Math.exp(-Math.max(-100, Math.min(100, event.deltaY)) * rate);
        // Zooming out at the fit has nothing to do: let the page have the wheel.
        if (factor < 1 && !this.mapZoomed) return;
        event.preventDefault();
        this.mapZoom = zoomAt(this.mapZoom, factor, p[0], p[1], this.mapZoomRect);
    }

    onScenePointerDown(event: PointerEvent) {
        // Touch is handled by the touch events (they can also pinch).
        if (event.pointerType === 'touch' || event.button !== 0 || !this.mapZoomed || !this.mapZoomRect) return;
        if (this.onZoomChrome(event.target)) return;
        const p = this.toScene(event.clientX, event.clientY);
        if (!this.inMapRect(p)) return;
        this.mapDrag = {
            id: event.pointerId,
            startX: event.clientX,
            startY: event.clientY,
            lastX: event.clientX,
            lastY: event.clientY,
            moved: false,
        };
        window.addEventListener('pointermove', this.onWindowPointerMove);
        window.addEventListener('pointerup', this.onWindowPointerUp);
        window.addEventListener('pointercancel', this.onWindowPointerUp);
    }

    // Methods, not arrow fields: Vue binds methods to the instance; a class-field arrow
    // would capture the data-collection object instead and never see the drag.
    onWindowPointerMove(event: PointerEvent) {
        const drag = this.mapDrag;
        if (!drag || event.pointerId !== drag.id || !this.mapZoomRect) return;
        if (!drag.moved && Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) < CLICK_SLOP_PX) return;
        drag.moved = true;
        const a = this.toScene(drag.lastX, drag.lastY);
        const b = this.toScene(event.clientX, event.clientY);
        drag.lastX = event.clientX;
        drag.lastY = event.clientY;
        if (a && b) this.mapZoom = panMapZoom(this.mapZoom, b[0] - a[0], b[1] - a[1], this.mapZoomRect);
    }

    onWindowPointerUp(event: PointerEvent) {
        if (!this.mapDrag || event.pointerId !== this.mapDrag.id) return;
        // A drag is not a click: swallow the click that the browser fires next.
        if (this.mapDrag.moved) this.suppressNextMapClick();
        this.endMapDrag();
    }

    private endMapDrag() {
        this.mapDrag = null;
        window.removeEventListener('pointermove', this.onWindowPointerMove);
        window.removeEventListener('pointerup', this.onWindowPointerUp);
        window.removeEventListener('pointercancel', this.onWindowPointerUp);
    }

    private suppressNextMapClick() {
        this.suppressMapClick = true;
        // If no click follows (the press ended off the map), don't eat a later one.
        setTimeout(() => (this.suppressMapClick = false), 400);
    }

    onMapClickCapture(event: MouseEvent) {
        if (!this.suppressMapClick) return;
        this.suppressMapClick = false;
        event.stopPropagation();
        event.preventDefault();
    }

    private touchMid(touches: TouchList): [number, number] {
        return [(touches[0].clientX + touches[1].clientX) / 2, (touches[0].clientY + touches[1].clientY) / 2];
    }

    /** The zoom buttons and the minimap take their own taps; gestures must not start there. */
    private onZoomChrome(target: EventTarget | null): boolean {
        return !!(target as Element | null)?.closest?.("[data-map-zoom-controls], [data-map-minimap]");
    }

    onMinimapClick(event: MouseEvent) {
        const m = this.minimap;
        const p = this.toScene(event.clientX, event.clientY);
        if (!m || !p || !this.mapZoomRect) return;
        const r = this.mapZoomRect;
        // Minimap point -> the matching point on the fitted map.
        this.mapZoom = centreOn(this.mapZoom, r.x + (p[0] - m.x) / m.scale, r.y + (p[1] - m.y) / m.scale, r);
    }

    get minimap() {
        const r = this.mapZoomRect;
        if (!r || !(this.mapZoomPx > 0)) return null;
        const box = minimapBox(r, this.mapZoomPx);
        const v = visibleRect(this.mapZoom, r);
        const to = (x: number, y: number) => [box.x + (x - r.x) * box.scale, box.y + (y - r.y) * box.scale];
        const [vx, vy] = to(v.x, v.y);
        const round = (n: number) => Math.round(n * 100) / 100;
        return {
            ...box,
            transform: `translate(${round(box.x - r.x * box.scale)}, ${round(box.y - r.y * box.scale)}) scale(${round(box.scale * 10000) / 10000})`,
            view: { x: vx, y: vy, width: v.width * box.scale, height: v.height * box.scale },
        };
    }

    onSceneTouchStart(event: TouchEvent) {
        if (this.onZoomChrome(event.target)) return;
        if (!this.mapZoomRect) this.updateMapZoomRect();
        if (!this.mapZoomRect) return;
        if (event.touches.length === 2) {
            const [mx, my] = this.touchMid(event.touches);
            if (!this.inMapRect(this.toScene(mx, my))) return;
            // Two fingers on the map pinch the map, not the page.
            event.preventDefault();
            this.mapTouch = {
                mode: 'pinch',
                startX: mx,
                startY: my,
                lastX: mx,
                lastY: my,
                dist: Math.hypot(
                    event.touches[0].clientX - event.touches[1].clientX,
                    event.touches[0].clientY - event.touches[1].clientY
                ),
                moved: true,
            };
            return;
        }
        if (event.touches.length !== 1 || !this.mapZoomed) {
            this.mapTouch = null;
            return;
        }
        const t = event.touches[0];
        if (!this.inMapRect(this.toScene(t.clientX, t.clientY))) return;
        // Not prevented here: a tap must still become a click.
        this.mapTouch = {
            mode: 'pan',
            startX: t.clientX,
            startY: t.clientY,
            lastX: t.clientX,
            lastY: t.clientY,
            dist: 0,
            moved: false,
        };
    }

    onSceneTouchMove(event: TouchEvent) {
        const touch = this.mapTouch;
        if (!touch || !this.mapZoomRect) return;
        if (touch.mode === 'pinch') {
            if (event.touches.length !== 2) return;
            event.preventDefault();
            const [mx, my] = this.touchMid(event.touches);
            const dist = Math.hypot(
                event.touches[0].clientX - event.touches[1].clientX,
                event.touches[0].clientY - event.touches[1].clientY
            );
            const a = this.toScene(touch.lastX, touch.lastY);
            const b = this.toScene(mx, my);
            if (a && b && touch.dist > 0) {
                let z = panMapZoom(this.mapZoom, b[0] - a[0], b[1] - a[1], this.mapZoomRect);
                z = zoomAt(z, dist / touch.dist, b[0], b[1], this.mapZoomRect);
                this.mapZoom = z;
            }
            touch.lastX = mx;
            touch.lastY = my;
            touch.dist = dist;
            return;
        }
        if (event.touches.length !== 1) return;
        const t = event.touches[0];
        if (!touch.moved && Math.hypot(t.clientX - touch.startX, t.clientY - touch.startY) < CLICK_SLOP_PX) return;
        touch.moved = true;
        // Panning a zoomed map: the page must not scroll underneath.
        event.preventDefault();
        const a = this.toScene(touch.lastX, touch.lastY);
        const b = this.toScene(t.clientX, t.clientY);
        touch.lastX = t.clientX;
        touch.lastY = t.clientY;
        if (a && b) this.mapZoom = panMapZoom(this.mapZoom, b[0] - a[0], b[1] - a[1], this.mapZoomRect);
    }

    onSceneTouchEnd(event: TouchEvent) {
        const touch = this.mapTouch;
        if (!touch) return;
        if (touch.mode === 'pinch' && event.touches.length === 1) {
            // One finger lifted mid-pinch: carry on as a pan with the other.
            const t = event.touches[0];
            this.mapTouch = this.mapZoomed
                ? { mode: 'pan', startX: t.clientX, startY: t.clientY, lastX: t.clientX, lastY: t.clientY, dist: 0, moved: true }
                : null;
            return;
        }
        if (event.touches.length > 0) return;
        if (touch.moved) this.suppressNextMapClick();
        this.mapTouch = null;
    }

    /**
     * Re-lay out only when the viewport itself changed size. The observer below also
     * fires for our OWN output — laying out the board changes the document's box — and
     * without this that would be a loop.
     */
    private onViewportResize = () => {
        const size = `${window.innerWidth}x${window.innerHeight}`;

        if (size === this.lastViewport) {
            return;
        }

        this.lastViewport = size;
        this.scheduleRelayout();
    };

    mounted() {
        // Chrome hides the phone model from the user agent; when asking for it
        // shows a foldable, switch to the phone layout.
        detectFoldableModel().then((found) => found && this.scheduleRelayout());
        window.addEventListener('resize', this.onViewportResize);
        window.addEventListener('orientationchange', this.onViewportResize);
        window.addEventListener('load', this.onViewportResize);

        if (window.visualViewport) {
            window.visualViewport.addEventListener('resize', this.onViewportResize);
        }

        // The one signal that does not depend on the browser dispatching an event:
        // being revealed changes the document's own box. Safari does not reliably fire
        // `resize` inside an iframe going from `display: none` to visible, and the
        // board then stays in the landscape layout with no toggle to escape it — the
        // measurement was taken at 0x0 and nothing ever asked again.
        if (typeof ResizeObserver !== 'undefined') {
            this.viewportObserver = new ResizeObserver(this.onViewportResize);
            this.viewportObserver.observe(document.documentElement);
        }

        this.scheduleRelayout();
    }

    beforeDestroy() {
        this.stopHousePickerWatch?.();
        this.emitter.removeListener('analysisMoneyResult', this.onAnalysisMoneyResult);
        if (this.pendingPlanTimer) clearTimeout(this.pendingPlanTimer);
        if (this.undoRequestTimer) clearTimeout(this.undoRequestTimer);
        if (this.undoCountdownTimer) clearTimeout(this.undoCountdownTimer);
        if (this.recentLocalUndoTimer) clearTimeout(this.recentLocalUndoTimer);
        window.removeEventListener('resize', this.onViewportResize);
        window.removeEventListener('orientationchange', this.onViewportResize);
        window.removeEventListener('load', this.onViewportResize);
        this.endMapDrag();
        if (this.mapWheelHintTimer) clearTimeout(this.mapWheelHintTimer);

        if (window.visualViewport) {
            window.visualViewport.removeEventListener('resize', this.onViewportResize);
        }

        if (this.viewportObserver) {
            this.viewportObserver.disconnect();
            this.viewportObserver = null;
        }
    }

    // A decorative visibility toggle must not even trigger a new measurement:
    // getBBox can vary fractionally as fonts and animations settle.
    get layoutPreferencesKey() {
        const preferences = { ...this.preferences };
        delete preferences.showUnselectedRegions;
        // Both presentations reserve identical button bounds; toggling is purely visual.
        delete preferences.textActions;
        return JSON.stringify(preferences);
    }

    // Portrait rows can grow when a resource breakdown opens. Desktop reuses
    // its reserved layout across state updates instead of moving click targets.
    @Watch('G')
    @Watch('layoutPreferencesKey')
    @Watch('hasPlanPanel')
    @Watch('reserveAutoPass')
    onSceneContentChanged() {
        this.scheduleRelayout();
    }

    get adjustedPlayerOrder() {
        return playerOrderForDisplay(this.G, this.preferences.adjustPlayerOrder);
    }

    playerBoardOffset(index: number): number {
        const ownIndex = this.player == null ? -1 : this.adjustedPlayerOrder.indexOf(this.player);
        const extraHeight = this.reserveAutoPass && ownIndex >= 0 && ownIndex < index ? PLAYER_SETTING_ROW_HEIGHT : 0;
        return 110 * index + extraHeight;
    }

    get uraniumMineRemoval(): number | undefined {
        if (!this.G || !this.G.uraniumMineMarket || !this.G.map.uraniumMineResupply) return undefined;
        const step = this.stacked ? this.G.step : this.displayedResupplyStep;
        return this.G.map.uraniumMineResupply[this.G.players.length - 2][step - 1];
    }

    resupplyPreviewStep: number | null = null;
    get displayedResupplyStep() {
        return this.resupplyPreviewStep ?? this.G?.step ?? 1;
    }
    @Watch('G.step')
    resetResupplyPreview() {
        this.resupplyPreviewStep = null;
    }

    getResourceResupply() {
        if (this.G) {
            let str = this.G.resourceResupply[this.displayedResupplyStep - 1];
            str = str.substr(1, str.length - 2);
            return str.split(',');
        }

        return [0, 0, 0, 0];
    }

    getResourceResupplyNorth() {
        if (this.G && this.G.resourceResupplyNorth) {
            let str = this.G.resourceResupplyNorth[this.displayedResupplyStep - 1];
            str = str.substr(1, str.length - 2);
            return str.split(',');
        }
        return null;
    }
}
</script>
<style lang="scss">
ul {
    margin-block-start: 0;
}

.game {
    display: flex;
    align-items: center;
    flex-direction: column;
}

// Once measured, the layout fits the viewport where possible and grows when
// needed to preserve readable cities and cards. A second CSS cap would shrink
// the whole board again, silently undoing those pixel-size floors.
.game:not(.stacked) #scene:not(.laid-out) {
    max-height: calc(100vh - 40px);
}

.planner-header {
    display: contents;
}
.planner-header.planning {
    width: 100%;
    box-sizing: border-box;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 12px;
    padding: 0 10px;
    color: white;
    background: black;
    position: sticky;
    top: 0;
    z-index: 10;
}
.planner-header.planning .statusBar {
    display: contents;
}
.planner-header.planning .status-message {
    min-width: 150px;
}
.statusBar {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 40px;
    box-sizing: border-box;
    padding: 0 10px;
    width: 100%;
    background-color: black;
    color: #fff;
    text-align: center;
    line-height: 1.3;
    font-size: 20px;
    position: sticky;
    top: 0;
    z-index: 10;
    flex-shrink: 0;
}
/* Middle East's Step 3 card draws: where the zoom hint shows, under the house-count track,
   clear of the market (John, 2026-12-16). Placed when it appears (stepCardNoticeAt); the
   default is just under the sticky status bar, for when the track is scrolled away. */
.step-card-notice {
    position: absolute;
    top: calc(100% + 8px);
    left: 12px;
    width: max-content;
    max-width: min(520px, calc(100% - 24px));
    text-align: left;
    box-sizing: border-box;
    padding: 10px 16px;
    border: 2px solid #f0c419;
    border-radius: 8px;
    background: rgba(0, 0, 0, 0.88);
    color: #fff;
    font-size: 16px;
    line-height: 1.35;
    text-align: center;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
    cursor: pointer;
}

.status-message {
    flex: 1;
    padding: 7px 0;
}

// A long opponent move must not push the cities away just before your turn.
// The complete message remains in the tooltip and journal; phones still wrap.
.game:not(.stacked) .status-message {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

@media (max-width: 600px) {
    .statusBar,
    .planner-header.planning {
        font-size: 16px;
    }
    .planner-header.planning .status-message {
        flex-basis: 100%;
        text-align: center;
    }
}

#scene {
    display: block;
    height: auto;
    flex: none;
    margin: 0 auto;
}

// Portrait: the scene is taller than the viewport by design (each row is scaled
// to the full width), so it must be allowed to overflow and scroll instead of
// being squeezed back into one screen.
.game.stacked {
    height: auto;
    align-items: stretch;

    #scene {
        max-height: none;
        flex-grow: 0;
        margin-top: 0;
    }
}

html {
    --powergrid-page-background: #e7ebda;
}

html[data-powergrid-theme='dark'] {
    --powergrid-page-background: #171717;
}

@media (prefers-color-scheme: dark) {
    html:not([data-powergrid-theme]) {
        --powergrid-page-background: #171717;
    }
}

body,
html {
    background: var(--powergrid-page-background);
    color: #263521;
    height: 100%;
    width: 100%;
    margin: 0;
    padding: 0;
}

text {
    font-family: 'Arial';
    pointer-events: none;
    dominant-baseline: central;

    -webkit-user-select: none;
    -moz-user-select: none;
    -ms-user-select: none;
    user-select: none;
}

.button {
    &[data-board-control]:focus-visible {
        outline: 2px solid black;
        outline-offset: 3px;
    }

    &.highlightButton {
        rect {
            stroke: blue;
            stroke-width: 4px;
        }
    }

    &.enabled {
        cursor: pointer;

        &:hover {
            // Only the outer surface reacts. Nested shapes, text and SVG images
            // are pictograms, not separate button backgrounds.
            > rect,
            > circle {
                fill: silver;
                stroke: white;
            }
        }
    }

    &:not(.enabled) {
        rect {
            stroke: silver;
        }

        circle {
            stroke: silver;
        }

        line {
            stroke: silver;
        }

        image {
            filter: invert(0.75);
        }

        text {
            fill: silver;
        }
    }
}

.modal {
    display: none; /* Hidden by default */
    position: fixed; /* Stay in place */
    // Above the sticky status bar (z-index 10), which is painted by the page behind
    // the overlay rather than through it. The modal opens 10vh down and the bar is a
    // fixed 40px, so on a short viewport — a phone held sideways — the bar landed on
    // the dialog's own header and covered the close button, leaving no way out of the
    // dialog at all.
    z-index: 20;
    // border-box keeps the overlay exactly as tall as the window. Without it the 10vh of
    // padding was added on top of the 100%, so the overlay reached 10vh below the window
    // and the end of a tall dialog (the last rows of Spending) could not be scrolled to.
    box-sizing: border-box;
    padding-top: 10vh; /* Location of the box */
    left: 0;
    top: 0;
    width: 100%; /* Full width */
    height: 100%; /* Full height */
    overflow: auto; /* Enable scroll if needed */
    background-color: rgba(0, 0, 0, 0.4); /* Black w/ opacity */

    &.visible {
        display: block;
    }
}

.modal-content {
    border-radius: 5px;
    background-color: #fefefe;
    margin: auto;
    padding: 10px 20px 20px 20px;
    border: 1px solid #888;
    box-sizing: border-box;
    max-width: 100%;
}

@media only screen and (min-width: 1240px) {
    .modal-content {
        position: absolute;
        left: 50%;
        transform: translate(-50%);
    }
}

.modal-body {
    max-height: calc(80vh - 64px);
    overflow: auto;
}

.log-line {
    padding: 5px;

    &:nth-last-child(even) {
        background: #ccc;
    }

    &:nth-last-child(odd) {
        background: #fff;
    }
}

.modal-title {
    font-size: 28px;
    font-weight: bold;
    text-align: center;
    margin-bottom: 10px;
}

.close {
    color: #aaaaaa;
    float: right;
    font-size: 28px;
    font-weight: bold;
}

.close:hover,
.close:focus {
    color: #000;
    text-decoration: none;
    cursor: pointer;
}

// Printed rules text keeps its authored line breaks, but a long unbroken run
// (a city list, a URL) must still fold rather than widen the dialog.
.map-specific-rules {
    display: block;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
}

// Tables are naturally wider than a phone (one column per player, plus a wide
// label column). Without a scroll container they simply overflowed the modal and
// the far columns were unreachable — on a 6-player game only the last player was
// visible. The container scrolls; the label column stays pinned so a value never
// loses its row.
.table-scroll {
    max-width: 100%;
    overflow-x: auto;
    -webkit-overflow-scrolling: touch;
}

.payment-table {
    border: 1px solid black;
    margin: 5px auto;

    tr {
        td {
            border: 1px solid black;
            text-align: center;
            padding: 0 10px 0 10px;
        }
    }
}

// The post-game popups: compact, readable tables in the board's sans-serif type.
.result-modal {
    width: 720px;
    font-family: Arial, sans-serif;
}
.result-table {
    margin: 0 auto;
    border-collapse: collapse;
    font-size: 15px;
    font-variant-numeric: tabular-nums;

    th,
    td {
        padding: 7px 10px;
        text-align: center;
        border-bottom: 1px solid #ddd;
        white-space: nowrap;
    }
    th {
        font-size: 13px;
        font-weight: 700;
        color: #444;
        white-space: normal;
        vertical-align: bottom;
    }
    tbody tr:nth-child(even) td {
        background-color: #f6f6f6;
    }
    .result-chip {
        display: inline-block;
        max-width: 140px;
        padding: 3px 8px;
        border-radius: 12px;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        vertical-align: middle;
        font-weight: 700;
        font-size: 14px;
    }
}
.standings-table {
    .result-player {
        text-align: left;
    }
    .result-place {
        font-weight: 700;
    }
    .result-winner td {
        background-color: #fff6cc !important;
    }
}
.stats-table {
    .result-label {
        position: sticky;
        left: 0;
        z-index: 1;
        min-width: 120px;
        max-width: 170px;
        white-space: normal;
        text-align: left;
        font-weight: 700;
        font-size: 13px;
        background-color: #fefefe;
        box-shadow: 2px 0 3px -2px rgba(0, 0, 0, 0.25);
    }
    tbody tr:nth-child(even) .result-label {
        background-color: #f6f6f6;
    }
}

// Phone-sized screens: shrink the columns so more than one player fits on
// screen before any scrolling is needed.
@media only screen and (max-width: 700px) {
    .modal-content {
        padding: 10px;
    }

    .result-table {
        font-size: 14px;

        th,
        td {
            padding: 6px 5px;
        }
        .result-chip {
            max-width: 84px;
            font-size: 13px;
            padding: 2px 6px;
        }
    }
    .stats-table .result-label {
        min-width: 86px;
        max-width: 104px;
        font-size: 12px;
    }

    .payment-table {
        tr td {
            padding: 0 6px;
        }
    }
}

.confirm-message {
    font-size: 18px;
    padding: 10px;
}

.confirm-buttons {
    text-align: center;
}

.confirm-button {
    margin: 15px 0 0 15px;
}

/* The colour draft's notice of custom colours already in the game. */
.custom-colors-notice {
    max-width: 440px;
    margin: 14px auto 0;
    padding: 10px 14px;
    border: 2px solid #c98a00;
    border-radius: 6px;
    background-color: #fff8e1;
    color: black;
    font-size: 1.15em;
    font-weight: 700;
    line-height: 1.35;
    text-align: center;
}
.custom-colors-chips {
    margin: 8px 0;
}
.custom-color-chip {
    display: inline-block;
    margin: 2px 4px;
    padding: 3px 12px;
    border: 1px solid rgba(0, 0, 0, 0.4);
    border-radius: 14px;
}
.custom-colors-mark {
    margin-top: 4px;
    font-size: 0.85em;
    font-weight: 400;
}
.confirm-button.color-too-close {
    opacity: 0.6;
    outline: 2px dashed #c98a00;
    outline-offset: 2px;
}
</style>

<style>
/* The draw pile's (i) button and the panel it opens over the pile. */
.deck-info-button {
    cursor: pointer;
}
.deck-info-button:focus-visible {
    outline: 2px solid black;
}
.deck-info-modal {
    width: 420px;
    font-size: 16px;
}
.deck-info-line {
    margin: 4px 0;
}
.deck-info-heading {
    margin: 12px 0 6px;
    font-weight: 700;
}
.deck-bottom-cards {
    display: block;
    width: 100%;
    height: auto;
}
.deck-info-note {
    margin-top: 6px;
    font-size: 13px;
    color: #444;
}
/* Your house skin button and its picker (the same look as the board options beside them). */
.house-look-button {
    cursor: pointer;
}
.house-look-button .house-look-background {
    fill: gainsboro;
}
.house-look-button:hover .house-look-background,
.house-look-button.open .house-look-background {
    fill: silver;
}
.house-look-button:focus,
.house-look-choice:focus {
    outline: none;
}
.house-look-panel {
    fill: #f4f1e8;
    stroke: #333;
    stroke-width: 1.5;
    filter: drop-shadow(0 2px 3px rgba(0, 0, 0, 0.35));
}
.house-look-choice {
    cursor: pointer;
}
.house-look-cell {
    fill: white;
    stroke: #bbb;
    stroke-width: 1;
}
.house-look-choice:hover .house-look-cell,
.house-look-choice:focus-visible .house-look-cell {
    fill: #e8eef1;
    stroke: #555;
}
.house-look-choice.current .house-look-cell {
    stroke: #1d6fb8;
    stroke-width: 2.5;
}
.house-look-choice.locked {
    cursor: default;
    opacity: 0.4;
}
.house-look-heart {
    font: bold 10px sans-serif;
    fill: #d6336c;
    text-anchor: end;
    pointer-events: none;
}
.journal-and-chat {
    width: 100%;
    display: grid;
    gap: 8px;
    margin: 8px 0;
    padding-bottom: env(safe-area-inset-bottom);
    align-items: start;
}
.journal-and-chat > * {
    min-width: 0;
}
.journal-and-chat .bgs-game-chat {
    margin: 0;
}
@media (min-width: 1000px) {
    .journal-and-chat {
        grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .journal-and-chat {
        --feed-panel-height: 280px;
        --feed-body-height: calc(var(--feed-panel-height) - 42px);
    }
    .journal-and-chat .inline-game-log,
    .journal-and-chat .bgs-game-chat {
        padding: 10px 14px;
    }
    .journal-and-chat details[open] {
        height: var(--feed-panel-height);
    }
    .journal-and-chat summary {
        line-height: 20px;
    }
    .journal-and-chat .journal-feed {
        height: calc(var(--feed-body-height) - 8px);
        max-height: none;
    }
    .journal-and-chat .chat-body {
        height: var(--feed-body-height);
        display: flex;
        flex-direction: column;
    }
    .journal-and-chat .chat-messages {
        flex: 1;
        min-height: 0;
        max-height: none;
    }
    .journal-and-chat .chat-composer,
    .journal-and-chat .chat-status {
        flex-shrink: 0;
    }
}
</style>

<style scoped>
.analysis-money-form {
    max-width: 420px;
}
.analysis-money-form input {
    font-size: 1.2em;
    margin: 8px;
    width: 8em;
}
.analysis-money-form button {
    margin: 8px;
    padding: 8px 16px;
}
.map-zoom-button {
    cursor: pointer;
}
.map-zoom-button rect {
    fill: rgba(255, 255, 255, 0.85);
    stroke: rgba(0, 0, 0, 0.45);
    stroke-width: 1;
}
.map-zoom-button text {
    font: bold 17px sans-serif;
    text-anchor: middle;
    dominant-baseline: middle;
    fill: #222;
    pointer-events: none;
    user-select: none;
}
.map-zoom-button.disabled {
    cursor: default;
    opacity: 0.35;
}
.map-zoom-hit {
    cursor: grab;
}
.map-wheel-hint {
    opacity: 0;
    transition: opacity 0.25s ease;
}
.map-wheel-hint.shown {
    opacity: 1;
    transition: opacity 0.1s ease;
}
.map-wheel-hint rect {
    fill: rgba(0, 0, 0, 0.6);
}
.map-wheel-hint text {
    font: 600 13px sans-serif;
    fill: #fff;
    text-anchor: middle;
    dominant-baseline: middle;
    user-select: none;
}
.map-zoom-outline {
    fill: none;
    stroke: rgba(255, 255, 255, 0.6);
}
.map-minimap-edge {
    fill: none;
    stroke: rgba(0, 0, 0, 0.4);
}
.map-minimap-frame {
    fill: rgba(255, 255, 255, 0.78);
    stroke: none;
}
[data-map-minimap] {
    cursor: pointer;
}
.map-minimap-view {
    fill: rgba(255, 165, 0, 0.12);
    stroke: #e65c00;
}
</style>
