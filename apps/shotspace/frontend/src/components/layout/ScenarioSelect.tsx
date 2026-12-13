import { chakra } from '@chakra-ui/react';
import { scenarioOptions } from '../../app/scenarios';
import type { Scenario } from '../../app/types';

const SelectBase = chakra('select');

export function ScenarioSelect({
  value,
  onChange,
}: {
  value: Scenario;
  onChange: (scenario: Scenario) => void;
}) {
  return (
    <SelectBase
      aria-label="场景预览"
      value={value}
      position="fixed"
      left="-9999px"
      top="0"
      width="1px"
      height="1px"
      opacity={0}
      tabIndex={-1}
      onChange={(event) => onChange(event.currentTarget.value as Scenario)}
    >
      {scenarioOptions.map((option) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </SelectBase>
  );
}
