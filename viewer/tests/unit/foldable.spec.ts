import { detectFoldableModel, isFoldableModel, isFoldablePhone, resetFoldableDetection } from '@/util/foldable';
import { expect } from 'chai';

describe('foldable phones', () => {
    const realUserAgent = Object.getOwnPropertyDescriptor(window.navigator, 'userAgent');
    const realMatchMedia = window.matchMedia;
    const realScreen = Object.getOwnPropertyDescriptor(window, 'screen');

    function fake({
        userAgent = 'Mozilla/5.0 (Linux; Android 10; K) Chrome/140.0 Mobile Safari/537.36',
        touch = true,
        screen = [412, 915],
        model,
    }: {
        userAgent?: string;
        touch?: boolean;
        screen?: number[];
        model?: string;
    }) {
        Object.defineProperty(window.navigator, 'userAgent', { value: userAgent, configurable: true });
        Object.defineProperty(window.navigator, 'userAgentData', {
            value: model === undefined ? undefined : { mobile: true, getHighEntropyValues: async () => ({ model }) },
            configurable: true,
        });
        window.matchMedia = ((query: string) => ({ matches: touch && query === '(pointer: coarse)' })) as any;
        Object.defineProperty(window, 'screen', { value: { width: screen[0], height: screen[1] }, configurable: true });
    }

    beforeEach(() => resetFoldableDetection());
    afterEach(() => {
        resetFoldableDetection();
        if (realUserAgent) Object.defineProperty(window.navigator, 'userAgent', realUserAgent);
        else delete (window.navigator as any).userAgent;
        delete (window.navigator as any).userAgentData;
        window.matchMedia = realMatchMedia;
        if (realScreen) Object.defineProperty(window, 'screen', realScreen);
    });

    it('knows the foldable models', () => {
        for (const model of ['SM-F966U', 'SM-F976B', 'SM-F731B', 'Pixel Fold', 'Pixel 9 Pro Fold', 'CPH2551']) {
            expect(isFoldableModel(model), model).to.equal(true);
        }
        for (const model of ['SM-S928U', 'Pixel 9 Pro', 'iPhone', 'SM-X710', '']) {
            expect(isFoldableModel(model), model).to.equal(false);
        }
    });

    it('spots a Fold by its user agent, even folded shut', () => {
        fake({ userAgent: 'Mozilla/5.0 (Linux; Android 16; SAMSUNG SM-F976B) Mobile Safari/537.36' });
        expect(isFoldablePhone()).to.equal(true);
    });

    it('spots an open foldable by its nearly square touch screen, and remembers it', () => {
        fake({ screen: [904, 1007] });
        expect(isFoldablePhone()).to.equal(true);
        fake({ screen: [374, 832] });
        expect(isFoldablePhone()).to.equal(true);
    });

    it('leaves phones, tablets and square desktop screens alone', () => {
        fake({ screen: [412, 915] });
        expect(isFoldablePhone()).to.equal(false);
        fake({ screen: [820, 1180] });
        expect(isFoldablePhone()).to.equal(false);
        fake({ screen: [1600, 1440], touch: false });
        expect(isFoldablePhone()).to.equal(false);
    });

    it('asks Client Hints for the model when the user agent hides it', async () => {
        fake({ model: 'SM-F966U' });
        expect(isFoldablePhone()).to.equal(false);
        expect(await detectFoldableModel()).to.equal(true);
        expect(isFoldablePhone()).to.equal(true);
    });

    it('does not switch layouts for an ordinary phone model', async () => {
        fake({ model: 'SM-S928U' });
        expect(await detectFoldableModel()).to.equal(false);
        expect(isFoldablePhone()).to.equal(false);
    });
});
