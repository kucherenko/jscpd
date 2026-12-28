import {ensureDirSync} from 'fs-extra';
import {replaceFileSync} from '../utils/replace-file';
import {getOption, IBlamedLines, IClone, IOptions, IStatistic, ITokenLocation} from '@jscpd/core';
import {getPath} from '../utils/reports';
import {green} from 'colors/safe';
import {join} from "path";
import {IReporter} from '..';

interface IDuplication {
	format: string;
	lines: number;
	tokens: number;
	firstFile: {
		name: string;
		start: number;
		end: number;
		startLoc: ITokenLocation;
		endLoc: ITokenLocation;
		blame?: IBlamedLines;
	};
	secondFile: {
		name: string;
		start: number;
		end: number;
		startLoc: ITokenLocation;
		endLoc: ITokenLocation;
		blame?: IBlamedLines;
	};
	fragment: string;
}

interface IJsonReport {
	duplicates: IDuplication[];
	statistics: IStatistic;
}

export class JsonReporter implements IReporter {

  constructor(private options: IOptions) {
  }

  public generateJson(clones: IClone[], statistics: IStatistic): IJsonReport {
    return {
      statistics,
      duplicates: clones.map(clone => this.cloneFound(clone))
    };
  }

  public report(clones: IClone[], statistic: IStatistic): void {
    const json = this.generateJson(clones, statistic);
    ensureDirSync(getOption('output', this.options));
    replaceFileSync(getOption('output', this.options) + '/jscpd-report.json', JSON.stringify(json, null, '  '));
    console.log(green(`JSON report saved to ${join(this.options.output as string, 'jscpd-report.json')}`));
  }

  private cloneFound(clone: IClone): IDuplication {
    const startLineA = clone.duplicationA.start.line;
    const endLineA = clone.duplicationA.end.line;
    const startLineB = clone.duplicationB.start.line;
    const endLineB = clone.duplicationB.end.line;

    return {
      format: clone.format,
      lines: endLineA - startLineA + 1,
      fragment: clone.duplicationA.fragment as string,
      tokens: clone.duplicationA.end.position && clone.duplicationA.start.position !== undefined
        ? clone.duplicationA.end.position - clone.duplicationA.start.position
        : 0,
      firstFile: {
        name: getPath(clone.duplicationA.sourceId, this.options),
        start: startLineA,
        end: endLineA,
        startLoc: clone.duplicationA.start,
        endLoc: clone.duplicationA.end,
        blame: clone.duplicationA.blame,
      },
      secondFile: {
        name: getPath(clone.duplicationB.sourceId, this.options),
        start: startLineB,
        end: endLineB,
        startLoc: clone.duplicationB.start,
        endLoc: clone.duplicationB.end,
        blame: clone.duplicationB.blame,
      },
    };
  }
}
